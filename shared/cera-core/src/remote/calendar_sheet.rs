//! The Calendar app's calendars' sheets (DESIGN.md, "Calendars, Proton's extras", "Get Info / Calendar Settings",
//! "Import and export, a basic"; docs/design/mac.md, 3.3): New Calendar…, Subscribe to Calendar…, Add Holidays…, a
//! calendar's Settings, Import…, Export… and Delete Calendar…. Each sheet is a form the core holds for the app
//! (`calendar_sheets::Form`), filled from what the windows list and the core keeps, changed field by field, checked
//! and done here with GNOME's words; an export or an import runs here as a job the app asks after while its sheet
//! shows. Each asks Proton what GNOME's dialog asks for the same (`tests/core/guard.rs`): opening a sheet reads what is
//! kept, and Proton only for the holidays' directory and a calendar's own settings, each kept after.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::calendar::CalendarJob;
use cera_wire::messages::{CalendarAnswer, CalendarRequest, ImportFile, Question, SheetEdit};

use super::Inner;
use super::calendar::{SheetAccount, zone_shown};
use super::calendar_edit::clock_of;
use crate::calendar::{CalendarKind, ExportProgress, ImportProgress};
use crate::calendar_sheets::{self as words, Account, Form, Kind, Target};
use crate::core::OpenAccount;

/// The sheets and jobs open in the Calendar apps, by session.
#[derive(Default)]
pub(super) struct Sheets {
    next: AtomicU64,
    forms: Mutex<HashMap<u64, Arc<tokio::sync::Mutex<Opened>>>>,
    jobs: Mutex<HashMap<u64, Arc<Job>>>,
}

/// A sheet and the accounts it chooses among.
struct Opened {
    form: Form,
    opens: HashMap<String, Arc<OpenAccount>>,
    /// The account of the calendar whose Settings these are.
    settings_user: String,
}

impl Sheets {
    /// The next session's number, for a sheet or a booking page's dialog.
    pub(super) fn next_session(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl Opened {
    fn open(&self) -> Option<Arc<OpenAccount>> {
        let user = match self.form.kind {
            Kind::Settings => self.settings_user.clone(),
            _ => self.form.user()?.to_owned(),
        };
        self.opens.get(&user).cloned()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(words: impl Into<String>) -> CalendarAnswer {
    CalendarAnswer::Refused { words: words.into(), retry: false }
}

/// An export or an import on its way, or ended.
struct Job {
    session: u64,
    export: Option<Arc<ExportProgress>>,
    import: Option<Arc<ImportProgress>>,
    ended: Mutex<Option<Ended>>,
}

enum Ended {
    Exported { body: String, name: String, ics: String },
    Imported { message: String, lines: Vec<String> },
    Failed { words: &'static str, said: String },
    Stopped,
}

impl Job {
    fn shown(&self) -> CalendarJob {
        let ended = locked(&self.ended);
        let (title, close) = (if self.export.is_some() { words::EXPORT_TITLE } else { words::IMPORT_TITLE }, words::CANCEL);
        let mut job = CalendarJob { session: self.session, title: title.into(), close: close.into(), ..CalendarJob::default() };
        if self.export.is_some() {
            words::SAVE_ICS.clone_into(&mut job.save);
        }
        match &*ended {
            None => {
                job.running = true;
                if let Some(progress) = &self.export {
                    job.words = progress.words();
                    job.done = progress.done.load(Ordering::Relaxed) as u64;
                    job.total = progress.total.load(Ordering::Relaxed) as u64;
                }
                if let Some(progress) = &self.import {
                    words::IMPORT_WAIT.clone_into(&mut job.words);
                    job.lines = vec![progress.words()];
                    job.done = progress.imported.load(Ordering::Relaxed) as u64;
                    job.total = progress.total.load(Ordering::Relaxed) as u64;
                }
            }
            Some(Ended::Exported { body, name, .. }) => {
                job.words.clone_from(body);
                job.file.clone_from(name);
                job.done = 1;
                job.total = 1;
            }
            Some(Ended::Imported { message, lines }) => {
                job.words.clone_from(message);
                job.lines.clone_from(lines);
            }
            Some(Ended::Failed { words, said }) => {
                (*words).clone_into(&mut job.words);
                job.said = Some(said.clone());
            }
            Some(Ended::Stopped) => {}
        }
        if ended.is_some() {
            words::CLOSE.clone_into(&mut job.close);
        }
        job
    }

    fn stop(&self) {
        if let Some(progress) = &self.export {
            progress.cancelled.store(true, Ordering::Relaxed);
        }
        if let Some(progress) = &self.import {
            progress.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

/// Whether `request` is one of the sheets', for [`answer`].
pub(super) fn is_sheets(request: &CalendarRequest) -> bool {
    matches!(
        request,
        CalendarRequest::Sheet { .. }
            | CalendarRequest::SheetEdit { .. }
            | CalendarRequest::SheetFile { .. }
            | CalendarRequest::SheetDo { .. }
            | CalendarRequest::SheetClose { .. }
            | CalendarRequest::Booking { .. }
            | CalendarRequest::DeleteCalendar { .. }
            | CalendarRequest::Export { .. }
            | CalendarRequest::Job { .. }
            | CalendarRequest::JobFile { .. }
            | CalendarRequest::JobStop { .. }
    )
}

/// Answers one of the sheets' requests, `tail` a file's bytes (the import's), with the answer's own tail (an export's
/// file).
pub(super) async fn answer(inner: &Arc<Inner>, request: CalendarRequest, tail: Vec<u8>) -> (CalendarAnswer, Vec<u8>) {
    let sheets = &inner.calendar_sheets;
    let answer = match request {
        CalendarRequest::Sheet { sheet, calendar, .. } if sheet == "new-booking-page" || sheet == "edit-booking-page" => {
            super::booking_sheet::open(inner, sheet == "edit-booking-page", calendar.as_deref()).await
        }
        CalendarRequest::Booking { key, act, confirmed } => super::booking_sheet::act(inner, &key, &act, confirmed).await,
        CalendarRequest::Sheet { sheet, calendar, text, languages } => open_sheet(inner, &sheet, calendar.as_deref(), text, languages).await,
        CalendarRequest::SheetEdit { session, edit } if super::booking_sheet::holds(inner, session) => super::booking_sheet::edited(inner, session, edit).await,
        CalendarRequest::SheetEdit { session, edit } => edited(inner, session, edit).await,
        CalendarRequest::SheetFile { session, file } => filed(inner, session, file, tail).await,
        CalendarRequest::SheetDo { session, .. } if super::booking_sheet::holds(inner, session) => super::booking_sheet::done(inner, session).await,
        CalendarRequest::SheetDo { session, asked } => done(inner, session, asked).await,
        CalendarRequest::SheetClose { session } => {
            super::booking_sheet::close(inner, session);
            locked(&sheets.forms).remove(&session);
            CalendarAnswer::Nothing
        }
        CalendarRequest::DeleteCalendar { calendar, confirmed } => delete(inner, &calendar, confirmed).await,
        CalendarRequest::Export { calendar } => export(inner, &calendar),
        CalendarRequest::Job { session } => match locked(&sheets.jobs).get(&session) {
            Some(job) => CalendarAnswer::Job { job: job.shown() },
            None => CalendarAnswer::Nothing,
        },
        CalendarRequest::JobFile { session } => {
            let job = locked(&sheets.jobs).get(&session).cloned();
            let file = job.as_ref().and_then(|job| match &*locked(&job.ended) {
                Some(Ended::Exported { name, ics, .. }) => Some((name.clone(), ics.clone())),
                _ => None,
            });
            return match file {
                Some((name, ics)) => (CalendarAnswer::File { name, said: words::EXPORTED_SAID.to_owned() }, ics.into_bytes()),
                None => (CalendarAnswer::Nothing, Vec::new()),
            };
        }
        CalendarRequest::JobStop { session } => {
            if let Some(job) = locked(&sheets.jobs).remove(&session) {
                job.stop();
            }
            CalendarAnswer::Nothing
        }
        _ => CalendarAnswer::Nothing,
    };
    (answer, Vec::new())
}

fn session_of(inner: &Inner) -> u64 {
    inner.calendar_sheets.next_session()
}

fn sheet_of(inner: &Inner, session: u64, form: &Form) -> CalendarAnswer {
    let clock = clock_of(inner, &zone_shown());
    CalendarAnswer::Sheet { sheet: form.sheet(session, &clock) }
}

/// The plan's limit for the account chosen, for the sheets that add a calendar: read from what is kept.
async fn limit_of(opened: &mut Opened) {
    let other = match opened.form.kind {
        Kind::NewCalendar => false,
        Kind::Subscribe | Kind::Holidays => true,
        Kind::Settings | Kind::Import => return,
    };
    opened.form.limit = match opened.open() {
        Some(open) => open.calendars_limit(other).await.ok().flatten(),
        None => None,
    };
}

/// A colour from Proton's, as the web calendar picks one at random.
fn random_colour() -> String {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| u64::from(since.subsec_nanos()));
    words::colour_for(seed)
}

async fn open_sheet(inner: &Arc<Inner>, sheet: &str, calendar: Option<&str>, text: Option<String>, languages: Vec<String>) -> CalendarAnswer {
    let Some(kind) = Kind::named(sheet) else { return CalendarAnswer::Nothing };
    // A file or a link opened as the app starts comes before its sidebar has listed the calendars: a moment's wait,
    // reading nothing.
    let mut listed = inner.calendars.listed();
    for _ in 0..50 {
        if listed.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        listed = inner.calendars.listed();
    }
    let listed: Vec<SheetAccount> = listed.unwrap_or_default();
    if listed.is_empty() {
        return if kind == Kind::Subscribe { refused(words::SIGN_IN_TO_SUBSCRIBE) } else { CalendarAnswer::Nothing };
    }
    let opens: HashMap<String, Arc<OpenAccount>> = listed.iter().map(|account| (account.user_id.clone(), Arc::clone(&account.open))).collect();
    let (hint_user, hint_calendar) = calendar.and_then(|key| key.split_once('/')).map_or(("", ""), |(user, id)| (user, id));
    let mut form = Form::new(kind);
    let mut settings_user = String::new();
    match kind {
        Kind::NewCalendar | Kind::Subscribe | Kind::Holidays => {
            // The account last chosen in the sidebar first (DESIGN.md, "New items in a merged view use the selected
            // place's account").
            let mut accounts: Vec<Account> = listed.iter().map(|account| Account { user_id: account.user_id.clone(), label: account.label.clone() }).collect();
            if let Some(at) = accounts.iter().position(|account| account.user_id == hint_user) {
                let first = accounts.remove(at);
                accounts.insert(0, first);
            }
            form.accounts = accounts;
            form.colour = random_colour();
            if kind == Kind::Subscribe {
                // A `webcal:` link opened is shown as the `https:` address Proton fetches.
                form.url = text.map(|text| crate::outside::typed_calendar_address(&text)).unwrap_or_default();
            }
            if kind == Kind::Holidays {
                let Some(first) = opens.get(&form.accounts[0].user_id).cloned() else { return CalendarAnswer::Nothing };
                let directory = match first.holidays_directory().await {
                    Ok(directory) if !directory.is_empty() => directory,
                    Ok(_) => return refused(words::NO_HOLIDAYS),
                    Err(problem) => return refused(words::holidays_unread(&problem.to_string())),
                };
                form.joined = listed
                    .iter()
                    .flat_map(|account| {
                        account.calendars.iter().filter(|each| each.kind == CalendarKind::Holidays).map(|each| (account.user_id.clone(), each.id.clone()))
                    })
                    .collect();
                let zone = zone_shown().iana_name().map(str::to_owned).unwrap_or_default();
                form.fill_holidays(directory, &zone, languages);
            }
        }
        Kind::Settings => {
            let Some((account, found)) =
                listed.iter().find_map(|account| (account.user_id == hint_user).then_some(account)?.calendars.iter().find(|each| each.id == hint_calendar).map(|each| (account, each.clone())))
            else {
                return refused("That calendar is gone");
            };
            let details = match account.open.calendar_details(&found.id).await {
                Ok(details) => Some(details),
                Err(_) if found.kind != CalendarKind::Mine => None,
                Err(problem) => return refused(words::settings_unread(&found.name, &problem.to_string())),
            };
            settings_user.clone_from(&account.user_id);
            // `Show others when I'm busy` is offered only on a plan that has busy slots: the plan's entitlements are
            // read as the sheet opens where they are not kept, once, as GNOME's dialog reads them (the maintainer,
            // 2027-01-01, D-0083), and kept until the plan changes; a free plan asks nothing.
            let busy = details.is_some() && account.open.busy_slots_offered().await;
            form.fill_settings(found, details, busy);
        }
        Kind::Import => {
            let several = listed.len() > 1;
            form.targets = listed
                .iter()
                .flat_map(|account| {
                    account.calendars.iter().filter(|each| each.writable).map(move |each| Target {
                        user_id: account.user_id.clone(),
                        calendar_id: each.id.clone(),
                        words: if several { format!("{} ({})", each.name, each.email) } else { each.name.clone() },
                    })
                })
                .collect();
            if form.targets.is_empty() {
                return refused(words::NO_WRITABLE);
            }
            form.target = form.targets.iter().position(|target| target.user_id == hint_user && target.calendar_id == hint_calendar).unwrap_or(0);
        }
    }
    let session = session_of(inner);
    let mut opened = Opened { form, opens, settings_user };
    limit_of(&mut opened).await;
    let answer = sheet_of(inner, session, &opened.form);
    locked(&inner.calendar_sheets.forms).insert(session, Arc::new(tokio::sync::Mutex::new(opened)));
    answer
}

fn form_of(inner: &Inner, session: u64) -> Option<Arc<tokio::sync::Mutex<Opened>>> {
    locked(&inner.calendar_sheets.forms).get(&session).cloned()
}

async fn edited(inner: &Arc<Inner>, session: u64, edit: SheetEdit) -> CalendarAnswer {
    let Some(form) = form_of(inner, session) else { return CalendarAnswer::Nothing };
    let mut opened = form.lock().await;
    let other_account = match edit {
        SheetEdit::Set { field, value } => opened.form.set(&field, &value),
        SheetEdit::AddReminder { field } => {
            opened.form.add_reminder(&field);
            false
        }
        SheetEdit::RemoveReminder { field, at } => {
            opened.form.remove_reminder(&field, at as usize);
            false
        }
        SheetEdit::SetReminder { field, at, value, email } => {
            opened.form.set_reminder(&field, at as usize, &value, email);
            false
        }
        SheetEdit::AddTime { .. } | SheetEdit::RemoveTime { .. } | SheetEdit::SetTime { .. } => false,
    };
    if other_account {
        limit_of(&mut opened).await;
        // Another account reads times without a zone in its own zone: the file is read again for it.
        if opened.form.kind == Kind::Import
            && let Some((name, bytes)) = opened.form.file.clone()
        {
            read_file(&mut opened, &name, &bytes).await;
        }
    }
    sheet_of(inner, session, &opened.form)
}

async fn read_file(opened: &mut Opened, name: &str, bytes: &[u8]) {
    let Some(open) = opened.open() else { return };
    opened.form.read = Some(match open.read_import(name, bytes).await {
        Ok(Ok(file)) => Ok(file),
        // As the web calendar: the reason in place of the text, and the file let go.
        Ok(Err(refusal)) => Err(refusal.to_string()),
        Err(problem) => Err(words::not_read(&problem.to_string())),
    });
    opened.form.read_for = opened.form.user().unwrap_or_default().to_owned();
}

async fn filed(inner: &Arc<Inner>, session: u64, file: ImportFile, bytes: Vec<u8>) -> CalendarAnswer {
    let Some(form) = form_of(inner, session) else { return CalendarAnswer::Nothing };
    let mut opened = form.lock().await;
    if !file.name.to_lowercase().ends_with(".ics") {
        opened.form.file = None;
        opened.form.read = Some(Err(words::ONLY_ICS.to_owned()));
        return sheet_of(inner, session, &opened.form);
    }
    if let Some(why) = file.unreadable.as_deref() {
        opened.form.file = None;
        opened.form.read = Some(Err(words::unreadable(&file.name, why)));
        return sheet_of(inner, session, &opened.form);
    }
    opened.form.file = Some((file.name.clone(), bytes.clone()));
    read_file(&mut opened, &file.name, &bytes).await;
    sheet_of(inner, session, &opened.form)
}

fn said_done(inner: &Inner, said: String) -> CalendarAnswer {
    CalendarAnswer::Done { said, undo: inner.calendar_edits.undoable(), key: None, seconds: 0 }
}

async fn done(inner: &Arc<Inner>, session: u64, asked: u32) -> CalendarAnswer {
    let Some(form) = form_of(inner, session) else { return CalendarAnswer::Nothing };
    let mut opened = form.lock().await;
    if let Err(why) = opened.form.check() {
        opened.form.banner = Some(why);
        return sheet_of(inner, session, &opened.form);
    }
    if !opened.form.ready() {
        return sheet_of(inner, session, &opened.form);
    }
    let Some(open) = opened.open() else { return CalendarAnswer::Nothing };
    let form = &opened.form;
    let made = match form.kind {
        Kind::NewCalendar => open.new_calendar(form.name.trim(), &form.colour, form.description.trim()).await.map(|_| words::created_said(form.name.trim())),
        Kind::Subscribe => {
            // `webcal:` and `webcals:` are how a calendar's address is often given; Proton fetches it over https.
            let url = crate::outside::typed_calendar_address(&form.url);
            open.subscribe_calendar(&url, &form.colour).await.map(|_| words::SUBSCRIBED_SAID.to_owned())
        }
        Kind::Holidays => {
            let Some(holidays) = form.holidays().cloned() else { return sheet_of(inner, session, form) };
            open.add_holidays(&holidays, &form.colour, &form.all_day, false).await.map(|_| words::holidays_said(&holidays.country))
        }
        Kind::Settings => {
            let Some(calendar) = form.calendar.clone() else { return CalendarAnswer::Nothing };
            if !form.changed() {
                drop(opened);
                locked(&inner.calendar_sheets.forms).remove(&session);
                return said_done(inner, String::new());
            }
            let name = form.name.trim().to_owned();
            match open.change_calendar(&calendar.id, &form.change()).await {
                Ok(_) => Ok(words::saved_said(&name)),
                Err(problem) => Err(problem),
            }
        }
        Kind::Import => return import(inner, session, &mut opened, asked),
    };
    match made {
        Ok(said) => {
            open.calendars_changed();
            drop(opened);
            locked(&inner.calendar_sheets.forms).remove(&session);
            said_done(inner, said)
        }
        Err(problem) => {
            // Proton's refusal in its words, and the sheet stays for another try.
            opened.form.banner = Some(match opened.form.kind {
                Kind::Settings => words::not_saved_said(opened.form.name.trim(), &words::refusal_words(&problem)),
                _ => words::refusal_words(&problem),
            });
            sheet_of(inner, session, &opened.form)
        }
    }
}

/// Import: the web calendar's questions first (a file of invitations, a file with parts that cannot be imported), each
/// asked once, then the events sent as a job.
fn import(inner: &Arc<Inner>, session: u64, opened: &mut Opened, asked: u32) -> CalendarAnswer {
    let Some(Ok(file)) = &opened.form.read else { return sheet_of(inner, session, &opened.form) };
    let name = opened.form.file.as_ref().map(|(name, _)| name.clone()).unwrap_or_default();
    let mut questions: Vec<CalendarAnswer> = Vec::new();
    if let Some((title, words_)) = file.invitation_question() {
        let question = Question { title: title.into(), words: words_, confirm: words::IMPORT.into(), cancel: words::CANCEL.into(), destructive: false };
        questions.push(CalendarAnswer::Confirm { question, link: None, said: None, details: Vec::new() });
    }
    if let Some((title, line)) = file.partial_question() {
        let confirm = if file.to_import() > 0 { words::CONTINUE_IMPORT } else { "" };
        let question = Question { title: title.into(), words: words::partial_body(&name), confirm: confirm.into(), cancel: words::CANCEL.into(), destructive: false };
        let mut details = vec![line];
        details.extend(file.problems.iter().map(cera_calendar::import::Problem::text));
        questions.push(CalendarAnswer::Confirm { question, link: None, said: None, details });
    }
    if let Some(question) = questions.into_iter().nth(asked as usize) {
        return question;
    }
    let (Some(open), Some(target)) = (opened.open(), opened.form.targets.get(opened.form.target).cloned()) else { return CalendarAnswer::Nothing };
    let Some(Ok(file)) = opened.form.read.take() else { return CalendarAnswer::Nothing };
    locked(&inner.calendar_sheets.forms).remove(&session);
    let progress = Arc::new(ImportProgress::default());
    progress.total.store(file.to_import(), Ordering::Relaxed);
    let job = Arc::new(Job { session, export: None, import: Some(Arc::clone(&progress)), ended: Mutex::new(None) });
    locked(&inner.calendar_sheets.jobs).insert(session, Arc::clone(&job));
    let running = Arc::clone(&job);
    tokio::spawn(async move {
        let ended = match open.import_events(&target.calendar_id, file, progress).await {
            Ok(imported) => {
                let (message, _, count) = imported.summary();
                let mut lines: Vec<String> = count.into_iter().collect();
                lines.extend(imported.failed);
                Ended::Imported { message, lines }
            }
            Err(problem) => Ended::Failed { words: words::IMPORT_FAILED, said: words::import_failed_said(&problem.to_string()) },
        };
        *locked(&running.ended) = Some(ended);
    });
    CalendarAnswer::Job { job: job.shown() }
}

fn find(inner: &Inner, key: &str) -> Option<(SheetAccount, crate::calendar::CalendarInfo)> {
    let (user, id) = key.split_once('/')?;
    let listed = inner.calendars.listed()?;
    let account = listed.into_iter().find(|account| account.user_id == user)?;
    let calendar = account.calendars.iter().find(|calendar| calendar.id == id)?.clone();
    Some((account, calendar))
}

/// Delete Calendar…: for a holiday calendar, which Proton takes off with no password, a question and then the removal
/// (`confirmed`); for any other says why it goes to Proton, whose yes opens the calendar's settings there (the app opens
/// the link) and says so.
async fn delete(inner: &Inner, key: &str, confirmed: bool) -> CalendarAnswer {
    let Some((account, calendar)) = find(inner, key) else { return refused("That calendar is gone") };
    if calendar.kind == CalendarKind::Holidays {
        if !confirmed {
            let (title, body) = words::remove_holidays_question(&calendar.name);
            return CalendarAnswer::Confirm {
                question: Question { title, words: body.into(), confirm: words::DELETE.into(), cancel: words::CANCEL.into(), destructive: true },
                link: None,
                said: None,
                details: Vec::new(),
            };
        }
        return match account.open.remove_holidays(&calendar.id).await {
            Ok(()) => {
                account.open.calendars_changed();
                said_done(inner, words::holidays_removed_said(&calendar.name))
            }
            Err(problem) => refused(words::holidays_not_removed_said(&calendar.name, &words::refusal_words(&problem))),
        };
    }
    let (title, body) = words::delete_question(&calendar.name);
    CalendarAnswer::Confirm {
        question: Question { title, words: body.into(), confirm: words::OPEN_IN_BROWSER.into(), cancel: words::CANCEL.into(), destructive: false },
        link: Some(crate::calendar::settings_page(&calendar.id)),
        said: Some(crate::account_pages::OPENED.to_owned()),
        details: Vec::new(),
    }
}

/// Export…: started at once, for a calendar of the person's own or shared with them.
fn export(inner: &Arc<Inner>, key: &str) -> CalendarAnswer {
    let Some((account, calendar)) = find(inner, key) else { return refused("That calendar is gone") };
    if !matches!(calendar.kind, CalendarKind::Mine | CalendarKind::Shared) {
        return refused(words::EXPORT_NONE);
    }
    let session = session_of(inner);
    let progress = Arc::new(ExportProgress::default());
    let job = Arc::new(Job { session, export: Some(Arc::clone(&progress)), import: None, ended: Mutex::new(None) });
    locked(&inner.calendar_sheets.jobs).insert(session, Arc::clone(&job));
    let running = Arc::clone(&job);
    tokio::spawn(async move {
        let ended = match account.open.export_calendar(&calendar.id, progress).await {
            Ok(exported) => Ended::Exported { body: words::export_body(&exported), name: exported.file_name.clone(), ics: exported.ics },
            Err(problem) if problem.to_string().contains(crate::calendar::EXPORT_CANCELLED) => Ended::Stopped,
            Err(problem) => Ended::Failed { words: words::EXPORT_FAILED, said: words::export_failed_said(&problem.to_string()) },
        };
        *locked(&running.ended) = Some(ended);
    });
    CalendarAnswer::Job { job: job.shown() }
}
