//! Adding calendars (DESIGN.md, "Calendars, Proton's extras"): New Calendar…, Subscribe to Calendar… and Add
//! Holidays…, from the main menu's Add Calendar and from Go To. Each an `AdwDialog` asking what the web calendar asks
//! (a name, colour and description; an address and a colour, Proton naming the calendar; a country, its language, a
//! colour and reminders), for the account last chosen in the sidebar, or another chosen in the dialog with two accounts or more.
//! The core makes the calendar as the web calendar makes it (`OpenAccount::new_calendar`, `subscribe_calendar`,
//! `add_holidays`); what Proton refuses is said in the dialog in its words, and the dialog stays for another try.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::{CALENDAR_COLOURS, CalendarKind, HolidaysCalendar, NAME_LONGEST, holidays_in_language, holidays_of_country};
use cera_core::core::OpenAccount;
use gtk::glib;

use super::{CalendarWindow, properties};
use crate::tasks;

/// One of Proton's colours, chosen at random, as the web calendar picks one for a new calendar (`getRandomAccentColor`).
fn random_colour() -> String {
    let pick = glib::random_int_range(0, CALENDAR_COLOURS.len() as i32) as usize;
    CALENDAR_COLOURS[pick].to_owned()
}

/// The accounts a calendar can be added to, as (user ID, label), the one whose calendar was last chosen in the
/// sidebar first (DESIGN.md, "New items in a merged view use the selected place's account").
fn accounts(window: &CalendarWindow) -> Vec<(String, String, Arc<OpenAccount>)> {
    let chosen = window.chosen_calendar().and_then(|key| key.split_once('/').map(|(user, _)| user.to_owned()));
    let mut all: Vec<(String, String, Arc<OpenAccount>)> = window
        .accounts()
        .into_iter()
        .map(|calendars| (calendars.account.user_id.clone(), crate::account_names::label(&calendars.account), calendars.open))
        .collect();
    if let Some(at) = chosen.and_then(|chosen| all.iter().position(|(user, _, _)| *user == chosen)) {
        let first = all.remove(at);
        all.insert(0, first);
    }
    all
}

/// An Account row choosing among `accounts`, shown with two or more; the first is chosen.
fn account_row(accounts: &[(String, String, Arc<OpenAccount>)]) -> Option<adw::ComboRow> {
    (accounts.len() > 1).then(|| {
        let names: Vec<&str> = accounts.iter().map(|(_, label, _)| label.as_str()).collect();
        adw::ComboRow::builder().title(cera_core::calendar_sheets::ACCOUNT).model(&gtk::StringList::new(&names)).build()
    })
}

fn chosen_account(accounts: &[(String, String, Arc<OpenAccount>)], row: Option<&adw::ComboRow>) -> Option<(String, Arc<OpenAccount>)> {
    let at = row.map_or(0, |row| row.selected() as usize);
    accounts.get(at).map(|(user, _, open)| (user.clone(), Arc::clone(open)))
}

/// A dialog's frame: Cancel and the action in the header, a banner for Proton's refusals above `page`.
struct Frame {
    dialog: adw::Dialog,
    action: gtk::Button,
    banner: adw::Banner,
}

fn frame(title: &str, action: &str, page: &adw::PreferencesPage, height: i32) -> Frame {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let button = gtk::Button::builder().label(action).css_classes(["suggested-action"]).build();
    header.pack_start(&cancel);
    header.pack_end(&button);
    toolbar.add_top_bar(&header);
    let banner = adw::Banner::new("");
    toolbar.add_top_bar(&banner);
    toolbar.set_content(Some(page));
    let dialog = adw::Dialog::builder().title(title).content_width(460).content_height(height).child(&toolbar).build();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    dialog.set_default_widget(Some(&button));
    Frame { dialog, action: button, banner }
}

impl Frame {
    /// Sends with the action's look while the core works, then says Proton's refusal or closes.
    fn working(&self, words: &str) {
        self.action.set_sensitive(false);
        self.action.set_label(words);
        self.banner.set_revealed(false);
    }

    fn refused(&self, action: &str, why: &str) {
        self.action.set_sensitive(true);
        self.action.set_label(action);
        self.banner.set_title(why);
        self.banner.set_revealed(true);
    }
}

/// The plan's limit on calendars for the account chosen (the core's `calendars_limit`, which asks nothing), read as
/// the dialog opens and when its account changes: the banner says it in the web calendar's words and the action
/// waits, as the web calendar's own limit does, rather than Proton refusing after the request.
/// `ready` is whether the dialog has what its action needs, apart from the limit.
fn check_limit(frame: &Rc<Frame>, open: Arc<OpenAccount>, other: bool, ready: bool) {
    let frame = Rc::clone(frame);
    tasks::run(async move { open.calendars_limit(other).await }, move |limit| {
        if let Ok(Some(why)) = limit {
            frame.banner.set_title(&why);
            frame.banner.set_revealed(true);
            frame.action.set_sensitive(false);
        } else {
            frame.banner.set_revealed(false);
            frame.action.set_sensitive(ready);
        }
    });
}

/// Checks the limit now and whenever the Account row changes.
fn follow_limit(frame: &Rc<Frame>, accounts: &[(String, String, Arc<OpenAccount>)], account: Option<&adw::ComboRow>, other: bool) {
    if let Some((_, open)) = chosen_account(accounts, account) {
        check_limit(frame, open, other, true);
    }
    if let Some(row) = account {
        let (frame, accounts) = (Rc::clone(frame), accounts.to_vec());
        row.connect_selected_notify(move |row| {
            if let Some((_, open)) = chosen_account(&accounts, Some(row)) {
                check_limit(&frame, open, other, true);
            }
        });
    }
}

/// The words of Proton's refusal, without the code the core keeps for itself.
pub(super) fn said(problem: &cera_core::mail::MailError) -> String {
    cera_core::calendar_sheets::refusal_words(problem)
}

fn colour_group(chosen: &Rc<RefCell<String>>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(cera_core::calendar_sheets::COLOUR).build();
    let current = chosen.borrow().clone();
    group.add(&properties::swatches(&current, chosen));
    group
}

/// New Calendar…: a name, a description and a colour; Create makes it with the web calendar's defaults.
pub fn new_calendar(window: &CalendarWindow) {
    let accounts = accounts(window);
    if accounts.is_empty() {
        return;
    }
    let page = adw::PreferencesPage::new();
    let own = adw::PreferencesGroup::new();
    let account = account_row(&accounts);
    if let Some(row) = &account {
        own.add(row);
    }
    let name = adw::EntryRow::builder().title(cera_core::calendar_sheets::NAME).activates_default(true).build();
    let description = adw::EntryRow::builder().title(cera_core::calendar_sheets::DESCRIPTION).activates_default(true).build();
    own.add(&name);
    own.add(&description);
    page.add(&own);
    let chosen = Rc::new(RefCell::new(random_colour()));
    page.add(&colour_group(&chosen));
    let frame = Rc::new(frame(cera_core::calendar_sheets::NEW_CALENDAR.title, cera_core::calendar_sheets::NEW_CALENDAR.action, &page, 460));
    follow_limit(&frame, &accounts, account.as_ref(), false);
    let focus = name.clone();
    {
        let (window, frame_, chosen) = (window.clone(), Rc::clone(&frame), Rc::clone(&chosen));
        frame.action.connect_clicked(move |_| {
            let words = name.text().trim().to_owned();
            if words.is_empty() {
                frame_.refused(cera_core::calendar_sheets::NEW_CALENDAR.action, cera_core::calendar_sheets::NEEDS_NAME);
                name.grab_focus();
                return;
            }
            if words.chars().count() > NAME_LONGEST {
                frame_.refused(cera_core::calendar_sheets::NEW_CALENDAR.action, &cera_core::calendar_sheets::name_too_long());
                return;
            }
            let Some((_, open)) = chosen_account(&accounts, account.as_ref()) else { return };
            frame_.working(cera_core::calendar_sheets::NEW_CALENDAR.working);
            let (colour, about) = (chosen.borrow().clone(), description.text().trim().to_owned());
            let (window, frame, title) = (window.clone(), Rc::clone(&frame_), words.clone());
            tasks::run(async move { open.new_calendar(&words, &colour, &about).await }, move |made| match made {
                Ok(_) => {
                    frame.dialog.close();
                    window.toast(&cera_core::calendar_sheets::created_said(&title));
                    window.relist();
                }
                Err(problem) => frame.refused(cera_core::calendar_sheets::NEW_CALENDAR.action, &said(&problem)),
            });
        });
    }
    frame.dialog.present(Some(window.window()));
    focus.grab_focus();
}

/// Subscribe to Calendar…: an address (filled in when one was given, a `webcal:` link opened) and a colour. Proton
/// checks the address first and says why it will not fetch one; the calendar it fetches is read-only, and named by
/// Proton from the calendar itself.
pub fn subscribe(window: &CalendarWindow, url: Option<&str>) {
    let accounts = accounts(window);
    if accounts.is_empty() {
        return;
    }
    let page = adw::PreferencesPage::new();
    let own = adw::PreferencesGroup::builder()
        .description(cera_core::calendar_sheets::SUBSCRIBE_ABOUT)
        .build();
    let account = account_row(&accounts);
    if let Some(row) = &account {
        own.add(row);
    }
    let address = adw::EntryRow::builder().title(cera_core::calendar_sheets::CALENDAR_URL).activates_default(true).input_purpose(gtk::InputPurpose::Url).build();
    if let Some(url) = url {
        address.set_text(url);
    }
    own.add(&address);
    page.add(&own);
    let chosen = Rc::new(RefCell::new(random_colour()));
    page.add(&colour_group(&chosen));
    let frame = Rc::new(frame(cera_core::calendar_sheets::SUBSCRIBE.title, cera_core::calendar_sheets::SUBSCRIBE.action, &page, 480));
    follow_limit(&frame, &accounts, account.as_ref(), true);
    {
        // A refusal of the address goes once it is changed; the plan's limit stays.
        let frame_ = Rc::clone(&frame);
        address.connect_changed(move |_| {
            if frame_.action.is_sensitive() {
                frame_.banner.set_revealed(false);
            }
        });
    }
    {
        let (window, frame_, chosen, address_row) = (window.clone(), Rc::clone(&frame), Rc::clone(&chosen), address.clone());
        frame.action.connect_clicked(move |_| {
            // `webcal:` and `webcals:` are how a calendar's address is often given; Proton fetches it over https.
            let url = cera_core::outside::typed_calendar_address(address_row.text().as_str());
            if url.is_empty() {
                frame_.refused(cera_core::calendar_sheets::SUBSCRIBE.action, cera_core::calendar_sheets::ENTER_ADDRESS);
                address_row.grab_focus();
                return;
            }
            let Some((_, open)) = chosen_account(&accounts, account.as_ref()) else { return };
            frame_.working(cera_core::calendar_sheets::SUBSCRIBE.working);
            let colour = chosen.borrow().clone();
            let (window, frame) = (window.clone(), Rc::clone(&frame_));
            tasks::run(async move { open.subscribe_calendar(&url, &colour).await }, move |made| match made {
                Ok(_) => {
                    frame.dialog.close();
                    window.toast(cera_core::calendar_sheets::SUBSCRIBED_SAID);
                    window.relist();
                }
                Err(problem) => frame.refused(cera_core::calendar_sheets::SUBSCRIBE.action, &said(&problem)),
            });
        });
    }
    frame.dialog.present(Some(window.window()));
    address.grab_focus();
}

/// The person's languages, as the locale gives them (`en_US.UTF-8` read as `en_US`), their first first.
fn languages() -> Vec<String> {
    glib::language_names()
        .iter()
        .map(|name| name.split(['.', '@']).next().unwrap_or_default().to_owned())
        .filter(|name| !name.is_empty() && name != "C" && name != "POSIX")
        .collect()
}

/// Add Holidays…: Proton's directory read first (once; the core keeps it), then a country (the one of the person's
/// time zone chosen and said so), its language when it has several, a colour and the reminders of its days.
pub fn add_holidays(window: &CalendarWindow) {
    let accounts = accounts(window);
    let Some((_, _, open)) = accounts.first() else { return };
    let (window, open) = (window.clone(), Arc::clone(open));
    tasks::run(async move { open.holidays_directory().await }, move |read| match read {
        Ok(directory) if !directory.is_empty() => build_holidays(&window, accounts, directory),
        Ok(_) => window.toast(cera_core::calendar_sheets::NO_HOLIDAYS),
        Err(problem) => window.toast(&cera_core::calendar_sheets::holidays_unread(&problem.to_string())),
    });
}

fn build_holidays(window: &CalendarWindow, accounts: Vec<(String, String, Arc<OpenAccount>)>, directory: Vec<HolidaysCalendar>) {
    let directory = Rc::new(directory);
    let languages = Rc::new(languages());
    let mut countries: Vec<(String, String)> = Vec::new();
    for calendar in directory.iter() {
        if !countries.iter().any(|(code, _)| *code == calendar.country_code) {
            countries.push((calendar.country_code.clone(), calendar.country.clone()));
        }
    }
    countries.sort_by(|a, b| a.1.cmp(&b.1));
    let zone = super::zone().iana_name().map(str::to_owned).unwrap_or_default();
    let suggested = cera_core::calendar::suggested_holidays(&directory, &zone, &languages).map(|calendar| calendar.country_code.clone());

    let page = adw::PreferencesPage::new();
    let own = adw::PreferencesGroup::builder().description(cera_core::calendar_sheets::HOLIDAYS_ABOUT).build();
    let account = account_row(&accounts);
    if let Some(row) = &account {
        own.add(row);
    }
    // As the web calendar: the time zone's country chosen and said so, else none until the person chooses one (a
    // combo row always shows an item, so the first then says to choose).
    let at_suggested = suggested.as_ref().and_then(|code| countries.iter().position(|(kept, _)| kept == code));
    if at_suggested.is_none() {
        countries.insert(0, (String::new(), cera_core::calendar_sheets::CHOOSE_COUNTRY.to_owned()));
    }
    let names: Vec<&str> = countries.iter().map(|(_, name)| name.as_str()).collect();
    let country = adw::ComboRow::builder().title(cera_core::calendar_sheets::COUNTRY).model(&gtk::StringList::new(&names)).enable_search(true).build();
    country.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<&gtk::Expression>, "string")));
    if let Some(at) = at_suggested {
        country.set_selected(at as u32);
        country.set_subtitle(cera_core::calendar_sheets::BY_ZONE);
    }
    let language = adw::ComboRow::builder().title(cera_core::calendar_sheets::LANGUAGE).build();
    own.add(&country);
    own.add(&language);
    page.add(&own);
    let chosen = Rc::new(RefCell::new(random_colour()));
    page.add(&colour_group(&chosen));
    let (reminders, rows) = properties::reminders(cera_core::calendar_sheets::NOTIFICATIONS, &[], true);
    page.add(&reminders);
    let frame = Rc::new(frame(cera_core::calendar_sheets::HOLIDAYS.title, cera_core::calendar_sheets::HOLIDAYS.action, &page, 620));

    // Whether the calendar chosen can be added: none chosen, one the account has already, or the plan's limit.
    let current: Rc<RefCell<Vec<HolidaysCalendar>>> = Rc::default();
    let check = {
        let (current, language, frame, window, accounts, account) =
            (Rc::clone(&current), language.clone(), Rc::clone(&frame), window.clone(), accounts.clone(), account.clone());
        Rc::new(move || {
            let Some((user, open)) = chosen_account(&accounts, account.as_ref()) else { return };
            let Some(picked) = current.borrow().get(language.selected() as usize).map(|calendar| calendar.calendar_id.clone()) else {
                check_limit(&frame, open, true, false);
                return;
            };
            let joined = window.accounts().into_iter().any(|calendars| {
                calendars.account.user_id == user
                    && calendars.calendars.iter().any(|calendar| calendar.kind == CalendarKind::Holidays && calendar.id == picked)
            });
            if joined {
                frame.refused(cera_core::calendar_sheets::HOLIDAYS.action, cera_core::calendar_sheets::ALREADY_ADDED);
                frame.action.set_sensitive(false);
            } else {
                check_limit(&frame, open, true, true);
            }
        })
    };
    // The country's languages, its preferred one chosen. The language row's own change while it is filled is not
    // followed: it would fill it again.
    let filling = Rc::new(std::cell::Cell::new(false));
    let fill = {
        let (directory, languages, countries, current, filling, check) =
            (Rc::clone(&directory), Rc::clone(&languages), countries.clone(), Rc::clone(&current), Rc::clone(&filling), Rc::clone(&check));
        let (country, language) = (country.clone(), language.clone());
        Rc::new(move || {
            let of_country: Vec<HolidaysCalendar> = countries
                .get(country.selected() as usize)
                .filter(|(code, _)| !code.is_empty())
                .map(|(code, _)| holidays_of_country(&directory, code).into_iter().cloned().collect())
                .unwrap_or_default();
            let preferred = of_country
                .first()
                .and_then(|first| holidays_in_language(&directory, &first.country_code, &languages))
                .map(|calendar| calendar.calendar_id.clone());
            filling.set(true);
            let names: Vec<&str> = of_country.iter().map(|calendar| calendar.language.as_str()).collect();
            language.set_model(Some(&gtk::StringList::new(&names)));
            if let Some(at) = preferred.and_then(|id| of_country.iter().position(|calendar| calendar.calendar_id == id)) {
                language.set_selected(at as u32);
            }
            filling.set(false);
            language.set_visible(of_country.len() > 1);
            current.replace(of_country);
            check();
        })
    };
    fill();
    {
        let (fill, country_row) = (Rc::clone(&fill), country.clone());
        country.connect_selected_notify(move |_| {
            country_row.set_subtitle("");
            fill();
        });
    }
    {
        let (check, filling) = (Rc::clone(&check), Rc::clone(&filling));
        language.connect_selected_notify(move |_| {
            if !filling.get() {
                check();
            }
        });
    }
    if let Some(row) = &account {
        let check = Rc::clone(&check);
        row.connect_selected_notify(move |_| check());
    }
    {
        let (window, frame_, chosen, current, language) = (window.clone(), Rc::clone(&frame), Rc::clone(&chosen), Rc::clone(&current), language.clone());
        frame.action.connect_clicked(move |_| {
            let Some(holidays) = current.borrow().get(language.selected() as usize).cloned() else { return };
            let Some((_, open)) = chosen_account(&accounts, account.as_ref()) else { return };
            frame_.working(cera_core::calendar_sheets::HOLIDAYS.working);
            let (colour, reminders) = (chosen.borrow().clone(), properties::shown(&rows));
            let (window, frame, title) = (window.clone(), Rc::clone(&frame_), holidays.country.clone());
            tasks::run(async move { open.add_holidays(&holidays, &colour, &reminders, false).await }, move |made| match made {
                Ok(_) => {
                    frame.dialog.close();
                    window.toast(&cera_core::calendar_sheets::holidays_said(&title));
                    window.relist();
                }
                Err(problem) => frame.refused(cera_core::calendar_sheets::HOLIDAYS.action, &said(&problem)),
            });
        });
    }
    frame.dialog.present(Some(window.window()));
}

/// Delete Calendar… on a holiday calendar: asked in the core's words, then taken off through `remove_holidays`.
fn delete_holidays(window: &CalendarWindow, user_id: &str, calendar: &cera_core::calendar::CalendarInfo) {
    use cera_core::calendar_sheets as words;
    let (heading, body) = words::remove_holidays_question(&calendar.name);
    let dialog = adw::AlertDialog::new(Some(&heading), Some(body));
    dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (window_, user, id, name) = (window.clone(), user_id.to_owned(), calendar.id.clone(), calendar.name.clone());
    dialog.connect_response(Some("delete"), move |_, _| {
        let Some(open) = super::edit::account(&window_, &user) else { return };
        let (window, id, name) = (window_.clone(), id.clone(), name.clone());
        tasks::run(async move { open.remove_holidays(&id).await }, move |done| {
            match done {
                Ok(()) => window.toast(&words::holidays_removed_said(&name)),
                Err(problem) => window.toast(&words::holidays_not_removed_said(&name, &words::refusal_words(&problem))),
            }
            window.relist();
        });
    });
    dialog.present(Some(window.window()));
}

/// Delete Calendar…: says why it goes to Proton, then opens the calendar's settings there and says so ("Opened in
/// your browser"), as every password-scoped action does (DESIGN.md, "Password-scoped actions").
pub(super) fn delete_at_proton(window: &CalendarWindow, user_id: &str, calendar: &cera_core::calendar::CalendarInfo) {
    // A holiday calendar is taken off here: Proton asks no password for it.
    if calendar.kind == cera_core::calendar::CalendarKind::Holidays {
        delete_holidays(window, user_id, calendar);
        return;
    }
    let (heading, body) = cera_core::calendar_sheets::delete_question(&calendar.name);
    let dialog = adw::AlertDialog::new(Some(&heading), Some(body));
    dialog.add_responses(&[("cancel", "_Cancel"), ("open", "_Open in Browser")]);
    dialog.set_response_appearance("open", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let (page, window_) = (cera_core::calendar::settings_page(&calendar.id), window.clone());
    dialog.connect_response(Some("open"), move |_, _| {
        let told = window_.clone();
        gtk::UriLauncher::new(&page).launch(Some(window_.window()), gtk::gio::Cancellable::NONE, move |result| {
            told.toast(if result.is_ok() { cera_core::account_pages::OPENED } else { "Cera could not open the browser" });
        });
    });
    dialog.present(Some(window.window()));
}
