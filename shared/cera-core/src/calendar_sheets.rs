//! The calendars' sheets (DESIGN.md, "Calendars, Proton's extras", "Get Info / Calendar Settings", "Import and export,
//! a basic"): New Calendar…, Subscribe to Calendar…, Add Holidays…, a calendar's Settings, Delete Calendar…, Export…
//! and Import…, every word GNOME's dialogs say and the Mac's sheets say the same, and the form each is as the core holds
//! it for the Mac (`remote::calendar_sheet`): its fields in order, its choices, what it checks before its action, and
//! the sheet the app draws (`cera_wire::calendar::CalendarSheet`). GNOME's dialogs read the words from here; what each
//! sheet asks Proton is `OpenAccount`'s (`new_calendar`, `subscribe_calendar`, `add_holidays`, `change_calendar`,
//! `export_calendar`, `import_events`), the same for both.

use cera_calendar::editing::{ALL_DAY_REMINDERS, TIMED_REMINDERS, reminder_words};
use cera_wire::calendar::{CalendarSheet, SheetChoice, SheetField, SheetReminder};
use jiff::civil::Time;

use crate::calendar::{
    CALENDAR_COLOURS, CalendarDetails, CalendarInfo, CalendarKind, DESCRIPTION_LONGEST, EVENT_LENGTHS, HolidaysCalendar, ImportFile, NAME_LONGEST, Reminder,
    holidays_in_language, holidays_of_country,
};

// The words of the sheets, GNOME's and the Mac's.

pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";
pub const ACCOUNT: &str = "Account";
pub const NAME: &str = "Name";
pub const DESCRIPTION: &str = "Description";
pub const COLOUR: &str = "Colour";
pub const CALENDAR_URL: &str = "Calendar URL";
pub const COUNTRY: &str = "Country";
pub const LANGUAGE: &str = "Language";
/// The country row's first item while no country is chosen (the zone named none).
pub const CHOOSE_COUNTRY: &str = "Choose a country";
/// Under the country chosen from the person's zone.
pub const BY_ZONE: &str = "Based on your time zone";
pub const NOTIFICATIONS: &str = "Notifications";
pub const ALL_DAY_NOTIFICATIONS: &str = "Notifications for All-Day Events";
pub const ADD_NOTIFICATION: &str = "Add Notification";
pub const REMINDER: &str = "Reminder";
pub const REMOVE_REMINDER: &str = "Remove Reminder";
/// A reminder's kinds, in order: on the person's devices, by email.
pub const REMINDER_KINDS: [&str; 2] = ["Notification", "Email"];
pub const NEW_EVENTS: &str = "New Events";
pub const NEW_EVENTS_ABOUT: &str = "What an event made in this calendar starts with";
pub const LENGTH: &str = "Length of New Events";
pub const THIS_CALENDAR: &str = "This Calendar";
pub const KIND: &str = "Kind";
pub const OWNER: &str = "Owner";
pub const YOUR_ACCESS: &str = "Your Access";
pub const SAVE: &str = "Save";

/// A sheet's title, its action's words, and the action's words while Proton is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Titles {
    pub title: &'static str,
    pub action: &'static str,
    pub working: &'static str,
}

pub const NEW_CALENDAR: Titles = Titles { title: "New Calendar", action: "Create", working: "Creating…" };
pub const SUBSCRIBE: Titles = Titles { title: "Subscribe to Calendar", action: "Subscribe", working: "Subscribing…" };
pub const HOLIDAYS: Titles = Titles { title: "Add Holidays", action: "Add", working: "Adding…" };

/// What Subscribe to Calendar says of what Proton does with the address.
pub const SUBSCRIBE_ABOUT: &str = "Proton fetches the calendar at this address and keeps it up to date, read-only, among your Subscribed calendars, \
                                   named as the calendar names itself. Its events can take a few minutes to show.";
pub const HOLIDAYS_ABOUT: &str = "A country's official public holidays, kept by Proton.";

pub const NEEDS_NAME: &str = "A calendar needs a name";
pub const ENTER_ADDRESS: &str = "Enter the calendar's address";
pub const ALREADY_ADDED: &str = "You already added this holidays calendar";
pub const SUBSCRIBED_SAID: &str = "Calendar added. It might take a few minutes to sync.";
pub const NO_HOLIDAYS: &str = "Proton lists no holiday calendars";

/// A name longer than Proton keeps.
pub fn name_too_long() -> String {
    format!("A name is at most {NAME_LONGEST} characters")
}

/// A name or a description longer than Proton keeps, in Calendar Settings.
pub fn too_long() -> String {
    format!("A name is at most {NAME_LONGEST} characters and a description {DESCRIPTION_LONGEST}")
}

pub fn created_said(title: &str) -> String {
    format!("Created “{title}”")
}

pub fn holidays_said(country: &str) -> String {
    format!("Added the holidays of {country}")
}

pub fn holidays_unread(problem: &str) -> String {
    format!("Proton's holiday calendars could not be read: {problem}")
}

pub fn settings_title(name: &str) -> String {
    format!("{name} Settings")
}

pub fn saved_said(name: &str) -> String {
    format!("Saved “{name}”")
}

pub fn not_saved_said(name: &str, problem: &str) -> String {
    format!("“{name}” could not be saved: {problem}")
}

pub fn settings_unread(name: &str, problem: &str) -> String {
    format!("The settings of “{name}” could not be read: {problem}")
}

/// Proton's refusal in its own words, without the code the core keeps for itself.
pub fn refusal_words(problem: &crate::mail::MailError) -> String {
    match problem {
        crate::mail::MailError::Proton(crate::problem::Problem::Refused { message, .. }) if !message.is_empty() => message.clone(),
        other => other.to_string(),
    }
}

/// Subscribe to Calendar… from a `webcal:` link opened with no account signed in.
pub const SIGN_IN_TO_SUBSCRIBE: &str = "Sign in to subscribe to this calendar";

/// A length of new events, in words.
pub fn length_words(minutes: u32) -> String {
    format!("{minutes} minutes")
}

/// What kind of calendar it is, in Calendar Settings' words.
pub fn kind_words(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Mine => "Yours",
        CalendarKind::Shared => "Shared with you",
        CalendarKind::Subscribed => "A subscription",
        CalendarKind::Holidays => "Holidays",
    }
}

/// What a person may do with a calendar shared with them (the member's write permission).
pub fn access_words(writable: bool) -> &'static str {
    if writable { "Can see and change its events" } else { "Can see its events" }
}

/// Delete Calendar…'s question: its heading, its body and its button. Deleting asks for the password, which stays with
/// Proton, so the calendar's settings open at Proton (DESIGN.md, "Password-scoped actions").
pub fn delete_question(name: &str) -> (String, &'static str) {
    (
        format!("Delete “{name}” at Proton?"),
        "Proton asks for your password to delete a calendar, and the password stays with Proton. This opens the calendar's settings in your browser.",
    )
}

pub const OPEN_IN_BROWSER: &str = "Open in Browser";

/// Delete Calendar… on a holiday calendar: Proton asks no password to take one off (the web calendar's
/// `DELETE /calendar/v1/{id}/managed`, `OpenAccount::remove_holidays`), so it is asked and done here, not sent to
/// Proton's page.
pub fn remove_holidays_question(name: &str) -> (String, &'static str) {
    (format!("Delete “{name}”?"), "This takes the holiday calendar off your calendars. You can add it again with Add Holidays…")
}

pub const DELETE: &str = "Delete";

pub fn holidays_removed_said(name: &str) -> String {
    format!("Deleted “{name}”")
}

pub fn holidays_not_removed_said(name: &str, problem: &str) -> String {
    format!("“{name}” could not be deleted: {problem}")
}

// Export… and Import…, in the web calendar's words.

pub const EXPORT_TITLE: &str = "Export calendar";
pub const EXPORT_LOADING: &str = "Loading events";
pub const SAVE_ICS: &str = "Save ICS File…";
pub const EXPORTED_SAID: &str = "Calendar exported";
pub const EXPORT_FAILED: &str = "The internet connection was interrupted, causing the export process to fail. Please try again.";
pub const EXPORT_NONE: &str = "Proton keeps a subscription's and a holiday calendar's events; they are not exported";
pub const EXPORT_DETAILS: &str = "Details about events that couldn't be exported:";

pub fn export_failed_said(problem: &str) -> String {
    format!("The calendar was not exported: {problem}")
}

/// What an export ended with: its count, its summary, and the first ten events it could not export.
pub fn export_body(exported: &crate::calendar::Exported) -> String {
    let mut body = format!("{}\n{}", exported.counted(), exported.summary());
    if !exported.failed.is_empty() {
        body.push_str("\n\n");
        body.push_str(EXPORT_DETAILS);
        for failure in exported.failed.iter().take(10) {
            body.push('\n');
            body.push_str(failure);
        }
        if exported.failed.len() > 10 {
            body.push_str(&format!("\nand {} more", exported.failed.len() - 10));
        }
    }
    body
}

pub const IMPORT_TITLE: &str = "Import events";
pub const IMPORT: &str = "Import";
pub const CHOOSE_FILE: &str = "Choose File…";
pub const NO_FILE: &str = "No file chosen";
pub const IMPORT_TO: &str = "Import to:";
pub const NO_WRITABLE: &str = "You need to have an active personal calendar to import your events from ICS.";
pub const IMPORT_WAIT: &str = "Please don't close the window before the importing process is finished.";
pub const IMPORT_FAILED: &str = "An unexpected error occurred. Import must be restarted.";
pub const ONLY_ICS: &str = "Only an .ics file can be imported: Proton's events carry no attachments";
pub const CONTINUE_IMPORT: &str = "Continue Import";

pub fn import_failed_said(problem: &str) -> String {
    format!("The events were not imported: {problem}")
}

/// A file that could not be read.
pub fn unreadable(name: &str, why: &str) -> String {
    format!("An error occurred reading your file \"{name}\". {why}")
}

pub fn not_read(problem: &str) -> String {
    format!("The file could not be read: {problem}")
}

/// What a file read holds, before anything is added (DESIGN.md: "shows how many events it holds").
pub fn holds(name: &str, file: &ImportFile) -> String {
    let count = file.to_import();
    let events = if count == 1 { "1 event".to_owned() } else { format!("{count} events") };
    let mut words = format!("\u{201c}{name}\u{201d} holds {events} to import.");
    let discarded = file.discarded();
    if discarded > 0 {
        words.push_str(&format!(" {discarded} more cannot be imported."));
    }
    words
}

/// The question a file with parts that cannot be imported asks, its body naming the file.
pub fn partial_body(name: &str) -> String {
    format!(
        "This file contains some data that we cannot import:\n\u{201c}{name}\u{201d}\n\nProton Calendar currently does not support certain event types, details and formats."
    )
}

/// A reminder's choices for a row: the form's offers, and the reminder's own where it is not among them.
fn reminder_choices(own: i64, all_day: bool, clock: &dyn Fn(Time) -> String) -> Vec<SheetChoice> {
    let mut minutes: Vec<i64> = if all_day { ALL_DAY_REMINDERS.to_vec() } else { TIMED_REMINDERS.to_vec() };
    if !minutes.contains(&own) {
        minutes.push(own);
        minutes.sort_unstable();
    }
    minutes.into_iter().map(|each| SheetChoice { value: each.to_string(), words: reminder_words(each, all_day, clock) }).collect()
}

/// The reminder Add Notification adds, as GNOME's row adds it.
pub fn added_reminder(all_day: bool) -> Reminder {
    Reminder { minutes_before: if all_day { ALL_DAY_REMINDERS[1] } else { 10 }, by_email: false }
}

/// Which sheet a form is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NewCalendar,
    Subscribe,
    Holidays,
    Settings,
    Import,
}

impl Kind {
    /// The sheet a request names (`new-calendar`, `subscribe-calendar`, `add-holidays`, `calendar-settings`, `import`).
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "new-calendar" => Self::NewCalendar,
            "subscribe-calendar" => Self::Subscribe,
            "add-holidays" => Self::Holidays,
            "calendar-settings" => Self::Settings,
            "import" | "import-events" | "calendar-import" => Self::Import,
            _ => return None,
        })
    }
}

/// An account a calendar may be added to, the one chosen in the sidebar first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub user_id: String,
    pub label: String,
}

/// A calendar an import may go to: its account and its key's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user_id: String,
    pub calendar_id: String,
    pub words: String,
}

/// One sheet as the core holds it for the Mac: what is typed and chosen so far, and what the sheet was opened with.
#[derive(Debug)]
pub struct Form {
    pub kind: Kind,
    pub accounts: Vec<Account>,
    pub account: usize,
    pub name: String,
    pub description: String,
    pub url: String,
    pub colour: String,
    /// Holidays: the countries the directory has (code, name), by name; the country chosen (empty while none is), and
    /// whether it is the person's zone's, said under it until another is chosen.
    pub countries: Vec<(String, String)>,
    pub country: String,
    pub by_zone: bool,
    pub directory: Vec<HolidaysCalendar>,
    pub languages: Vec<String>,
    /// The holiday calendar chosen (its ID), among the country's languages.
    pub language: String,
    /// The holiday calendars each account has joined, `(user, calendar)`.
    pub joined: Vec<(String, String)>,
    /// Settings: the calendar and what it gives its new events, where they were read.
    pub calendar: Option<CalendarInfo>,
    pub details: Option<CalendarDetails>,
    /// The plan has Proton's busy slots (`OpenAccount::kept_busy_slots_offered`, as kept): Calendar Settings then offers "Show others
    /// when I'm busy"; hidden, not greyed, on a plan without them.
    pub busy_offered: bool,
    /// "Show others when I'm busy" as it is chosen now.
    pub shows_busy: bool,
    pub length: u32,
    pub timed: Vec<Reminder>,
    pub all_day: Vec<Reminder>,
    /// Import: the calendars it may go to, the one chosen, and the file chosen and as read for the chosen account.
    pub targets: Vec<Target>,
    pub target: usize,
    pub file: Option<(String, Vec<u8>)>,
    pub read: Option<Result<ImportFile, String>>,
    pub read_for: String,
    /// The plan's limit on calendars for the account chosen, where it is reached.
    pub limit: Option<String>,
    /// Proton's refusal, or the form's own, until a field changes.
    pub banner: Option<String>,
}

impl Form {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            accounts: Vec::new(),
            account: 0,
            name: String::new(),
            description: String::new(),
            url: String::new(),
            colour: CALENDAR_COLOURS[0].to_owned(),
            countries: Vec::new(),
            country: String::new(),
            by_zone: false,
            directory: Vec::new(),
            languages: Vec::new(),
            language: String::new(),
            joined: Vec::new(),
            calendar: None,
            details: None,
            busy_offered: false,
            shows_busy: false,
            length: 30,
            timed: Vec::new(),
            all_day: Vec::new(),
            targets: Vec::new(),
            target: 0,
            file: None,
            read: None,
            read_for: String::new(),
            limit: None,
            banner: None,
        }
    }

    /// The account chosen.
    pub fn user(&self) -> Option<&str> {
        match self.kind {
            Kind::Settings => None,
            Kind::Import => self.targets.get(self.target).map(|target| target.user_id.as_str()),
            _ => self.accounts.get(self.account).map(|account| account.user_id.as_str()),
        }
    }

    /// Fills Add Holidays from Proton's directory: its countries by name, the zone's chosen and said so, else none
    /// until the person chooses one (the web calendar's `getSuggestedHolidaysCalendar`).
    pub fn fill_holidays(&mut self, directory: Vec<HolidaysCalendar>, zone: &str, languages: Vec<String>) {
        let mut countries: Vec<(String, String)> = Vec::new();
        for calendar in &directory {
            if !countries.iter().any(|(code, _)| *code == calendar.country_code) {
                countries.push((calendar.country_code.clone(), calendar.country.clone()));
            }
        }
        countries.sort_by(|a, b| a.1.cmp(&b.1));
        let suggested = crate::calendar::suggested_holidays(&directory, zone, &languages).map(|calendar| calendar.country_code.clone());
        self.countries = countries;
        self.directory = directory;
        self.languages = languages;
        self.by_zone = suggested.is_some();
        self.choose_country(suggested.unwrap_or_default());
    }

    fn choose_country(&mut self, code: String) {
        self.language = holidays_in_language(&self.directory, &code, &self.languages).map(|calendar| calendar.calendar_id.clone()).unwrap_or_default();
        if code.is_empty() {
            self.language.clear();
        }
        self.country = code;
    }

    /// The holiday calendar chosen.
    pub fn holidays(&self) -> Option<&HolidaysCalendar> {
        self.directory.iter().find(|calendar| calendar.calendar_id == self.language)
    }

    /// Fills Calendar Settings from the calendar and what it gives its new events (none where Proton gave nothing
    /// for a calendar not the person's own).
    pub fn fill_settings(&mut self, calendar: CalendarInfo, details: Option<CalendarDetails>, busy_offered: bool) {
        self.busy_offered = busy_offered && details.as_ref().is_some_and(|details| details.shows_busy.is_some());
        self.shows_busy = details.as_ref().and_then(|details| details.shows_busy).unwrap_or(false);
        self.name = calendar.name.clone();
        self.description = calendar.description.clone();
        self.colour = calendar.color.clone();
        if let Some(details) = &details {
            self.length = details.event_minutes;
            self.timed = details.timed_reminders.clone();
            self.all_day = details.all_day_reminders.clone();
        }
        self.calendar = Some(calendar);
        self.details = details;
    }

    /// A field changed; whether the account chosen changed with it (the limit is read again, an import's file read
    /// again for the account).
    pub fn set(&mut self, field: &str, value: &str) -> bool {
        let before = self.user().map(str::to_owned);
        match field {
            "account" => {
                if let Some(at) = self.accounts.iter().position(|account| account.user_id == value) {
                    self.account = at;
                }
            }
            "name" => self.name = value.to_owned(),
            "description" => self.description = value.to_owned(),
            "url" => self.url = value.to_owned(),
            "colour" => self.colour = value.to_owned(),
            "country" => {
                self.by_zone = false;
                self.choose_country(value.to_owned());
            }
            "language" => self.language = value.to_owned(),
            "length" => self.length = value.parse().unwrap_or(self.length),
            "busy" => self.shows_busy = value == "true",
            "target" => {
                if let Some(at) = self.targets.iter().position(|target| format!("{}/{}", target.user_id, target.calendar_id) == value) {
                    self.target = at;
                }
            }
            _ => return false,
        }
        // A refusal goes once the person changes what it was about; the plan's limit stays.
        self.banner = None;
        before.as_deref() != self.user()
    }

    fn reminders_mut(&mut self, field: &str) -> Option<(&mut Vec<Reminder>, bool)> {
        match field {
            "timed" => Some((&mut self.timed, false)),
            "all-day" => Some((&mut self.all_day, true)),
            _ => None,
        }
    }

    pub fn add_reminder(&mut self, field: &str) {
        if let Some((rows, all_day)) = self.reminders_mut(field) {
            rows.push(added_reminder(all_day));
        }
    }

    pub fn remove_reminder(&mut self, field: &str, at: usize) {
        if let Some((rows, _)) = self.reminders_mut(field)
            && at < rows.len()
        {
            rows.remove(at);
        }
    }

    pub fn set_reminder(&mut self, field: &str, at: usize, minutes: &str, email: bool) {
        if let Some((rows, _)) = self.reminders_mut(field)
            && let Some(row) = rows.get_mut(at)
        {
            row.minutes_before = minutes.parse().unwrap_or(row.minutes_before);
            row.by_email = email;
        }
    }

    /// What stops the action, in the core's words: none where it may go.
    pub fn check(&self) -> Result<(), String> {
        match self.kind {
            Kind::NewCalendar => {
                let name = self.name.trim();
                if name.is_empty() {
                    return Err(NEEDS_NAME.to_owned());
                }
                if name.chars().count() > NAME_LONGEST {
                    return Err(name_too_long());
                }
            }
            Kind::Subscribe => {
                if crate::outside::typed_calendar_address(&self.url).is_empty() {
                    return Err(ENTER_ADDRESS.to_owned());
                }
            }
            Kind::Holidays => {
                if self.already_added() {
                    return Err(ALREADY_ADDED.to_owned());
                }
            }
            Kind::Settings => {
                let name = self.name.trim();
                if name.is_empty() {
                    return Err(NEEDS_NAME.to_owned());
                }
                if name.chars().count() > NAME_LONGEST || self.description.trim().chars().count() > DESCRIPTION_LONGEST {
                    return Err(too_long());
                }
            }
            Kind::Import => {}
        }
        Ok(())
    }

    fn already_added(&self) -> bool {
        let user = self.user().unwrap_or_default();
        !self.language.is_empty() && self.joined.iter().any(|(owner, id)| owner == user && *id == self.language)
    }

    /// Whether the action may be pressed: what it needs is there and nothing stops it.
    pub fn ready(&self) -> bool {
        if self.limit.is_some() {
            return false;
        }
        match self.kind {
            Kind::NewCalendar => !self.name.trim().is_empty(),
            Kind::Subscribe => !self.url.trim().is_empty(),
            Kind::Holidays => !self.language.is_empty() && !self.already_added(),
            Kind::Settings => true,
            Kind::Import => matches!(self.read, Some(Ok(_))) && !self.targets.is_empty(),
        }
    }

    /// The change Save sends: each setting as it is now, those the calendar's kind keeps Proton's left out.
    pub fn change(&self) -> crate::calendar::CalendarChange {
        let mut change = crate::calendar::CalendarChange {
            name: Some(self.name.trim().to_owned()),
            color: Some(self.colour.clone()),
            description: Some(self.description.trim().to_owned()),
            ..crate::calendar::CalendarChange::default()
        };
        if let (Some(calendar), Some(_)) = (&self.calendar, &self.details) {
            let may = calendar.changeable();
            change.event_minutes = may.event_length.then_some(self.length);
            change.timed_reminders = may.timed_reminders.then(|| self.timed.clone());
            change.all_day_reminders = may.all_day_reminders.then(|| self.all_day.clone());
            // Only where the plan offers it, and only a change (`change_calendar` sends nothing for a setting as it was).
            change.shows_busy = self.busy_offered.then_some(self.shows_busy);
        }
        change
    }

    /// Whether Save would change anything: a Save that changes nothing closes without a word and asks Proton nothing.
    pub fn changed(&self) -> bool {
        let Some(calendar) = &self.calendar else { return false };
        let details = self.details.as_ref();
        self.name.trim() != calendar.name
            || self.description.trim() != calendar.description
            || !self.colour.eq_ignore_ascii_case(&calendar.color)
            || details.is_some_and(|details| details.event_minutes != self.length || details.timed_reminders != self.timed || details.all_day_reminders != self.all_day)
            || (self.busy_offered && details.is_some_and(|details| details.shows_busy != Some(self.shows_busy)))
    }

    /// The sheet the app draws, `working` while the action's request is on its way.
    pub fn sheet(&self, session: u64, clock: &dyn Fn(Time) -> String) -> CalendarSheet {
        let mut fields = Vec::new();
        let (titles, about) = match self.kind {
            Kind::NewCalendar => (NEW_CALENDAR, String::new()),
            Kind::Subscribe => (SUBSCRIBE, SUBSCRIBE_ABOUT.to_owned()),
            Kind::Holidays => (HOLIDAYS, HOLIDAYS_ABOUT.to_owned()),
            Kind::Settings => (Titles { title: "", action: SAVE, working: SAVE }, String::new()),
            Kind::Import => (Titles { title: IMPORT_TITLE, action: IMPORT, working: IMPORT }, String::new()),
        };
        if matches!(self.kind, Kind::NewCalendar | Kind::Subscribe | Kind::Holidays) && self.accounts.len() > 1 {
            let choices = self.accounts.iter().map(|account| SheetChoice { value: account.user_id.clone(), words: account.label.clone() }).collect();
            fields.push(choice("account", ACCOUNT, self.user().unwrap_or_default(), choices));
        }
        match self.kind {
            Kind::NewCalendar => {
                fields.push(text("name", NAME, &self.name, NAME_LONGEST, true));
                fields.push(text("description", DESCRIPTION, &self.description, DESCRIPTION_LONGEST, true));
                fields.push(section(COLOUR, ""));
                fields.push(colours(&self.colour, true));
            }
            Kind::Subscribe => {
                fields.push(text("url", CALENDAR_URL, &self.url, 0, true));
                fields.push(section(COLOUR, ""));
                fields.push(colours(&self.colour, true));
            }
            Kind::Holidays => self.holidays_fields(&mut fields, clock),
            Kind::Settings => self.settings_fields(&mut fields, clock),
            Kind::Import => self.import_fields(&mut fields),
        }
        let title = match self.kind {
            Kind::Settings => settings_title(self.calendar.as_ref().map_or("", |calendar| calendar.name.as_str())),
            _ => titles.title.to_owned(),
        };
        let about = match (self.kind, &self.read) {
            (Kind::Import, None) => crate::calendar::IMPORT_ABOUT.to_owned(),
            (Kind::Import, Some(Ok(file))) => holds(self.file.as_ref().map_or("", |(name, _)| name.as_str()), file),
            (Kind::Import, Some(Err(why))) => why.clone(),
            _ => about,
        };
        CalendarSheet {
            session,
            title,
            about,
            action: titles.action.to_owned(),
            cancel: CANCEL.to_owned(),
            fields,
            banner: self.limit.clone().or_else(|| self.banner.clone()),
            ready: self.ready(),
        }
    }

    fn holidays_fields(&self, fields: &mut Vec<SheetField>, clock: &dyn Fn(Time) -> String) {
        let mut countries: Vec<SheetChoice> = self.countries.iter().map(|(code, name)| SheetChoice { value: code.clone(), words: name.clone() }).collect();
        if self.country.is_empty() {
            countries.insert(0, SheetChoice { value: String::new(), words: CHOOSE_COUNTRY.to_owned() });
        }
        let mut country = choice("country", COUNTRY, &self.country, countries);
        country.search = true;
        if self.by_zone {
            BY_ZONE.clone_into(&mut country.detail);
        }
        fields.push(country);
        let of_country = holidays_of_country(&self.directory, &self.country);
        if of_country.len() > 1 {
            let languages = of_country.iter().map(|calendar| SheetChoice { value: calendar.calendar_id.clone(), words: calendar.language.clone() }).collect();
            fields.push(choice("language", LANGUAGE, &self.language, languages));
        }
        fields.push(section(COLOUR, ""));
        fields.push(colours(&self.colour, true));
        fields.push(section(NOTIFICATIONS, ""));
        fields.push(reminders("all-day", &self.all_day, true, clock));
    }

    fn settings_fields(&self, fields: &mut Vec<SheetField>, clock: &dyn Fn(Time) -> String) {
        let Some(calendar) = &self.calendar else { return };
        let may = calendar.changeable();
        fields.push(text("name", NAME, &self.name, NAME_LONGEST, may.name));
        fields.push(text("description", DESCRIPTION, &self.description, DESCRIPTION_LONGEST, may.description));
        fields.push(section(COLOUR, ""));
        fields.push(colours(&self.colour, may.color));
        if let Some(note) = calendar.settings_note() {
            fields.push(section(THIS_CALENDAR, &note));
            fields.push(info("kind", KIND, kind_words(calendar.kind)));
            if let Some(owner) = calendar.owner_shown() {
                fields.push(info("owner", OWNER, owner));
            }
            if calendar.kind == CalendarKind::Shared {
                fields.push(info("access", YOUR_ACCESS, access_words(calendar.writable)));
            }
        }
        if self.details.is_none() {
            return;
        }
        if may.event_length {
            let mut lengths = EVENT_LENGTHS.to_vec();
            if !lengths.contains(&self.length) {
                lengths.push(self.length);
                lengths.sort_unstable();
            }
            fields.push(section(NEW_EVENTS, NEW_EVENTS_ABOUT));
            let choices = lengths.iter().map(|minutes| SheetChoice { value: minutes.to_string(), words: length_words(*minutes) }).collect();
            fields.push(choice("length", LENGTH, &self.length.to_string(), choices));
        }
        if may.timed_reminders {
            fields.push(section(NOTIFICATIONS, ""));
            fields.push(reminders("timed", &self.timed, false, clock));
        }
        if may.all_day_reminders {
            // A holiday calendar has only all-day events, so these are its only notifications, as the web calendar names them.
            fields.push(section(if may.timed_reminders { ALL_DAY_NOTIFICATIONS } else { NOTIFICATIONS }, ""));
            fields.push(reminders("all-day", &self.all_day, true, clock));
        }
        // On a plan with busy slots only (hidden, not greyed, on one without), for every kind, as the web calendar offers it.
        if self.busy_offered {
            fields.push(section(cera_calendar::busy::BUSY_TIMES, ""));
            fields.push(SheetField {
                key: "busy".into(),
                kind: "switch".into(),
                title: cera_calendar::busy::SHOW_OTHERS.into(),
                detail: cera_calendar::busy::SHOW_OTHERS_ABOUT.into(),
                value: self.shows_busy.to_string(),
                enabled: true,
                ..SheetField::default()
            });
        }
    }

    fn import_fields(&self, fields: &mut Vec<SheetField>) {
        fields.push(SheetField {
            key: "file".into(),
            kind: "file".into(),
            title: CHOOSE_FILE.into(),
            detail: NO_FILE.into(),
            value: self.file.as_ref().filter(|_| !matches!(self.read, Some(Err(_)))).map(|(name, _)| name.clone()).unwrap_or_default(),
            enabled: true,
            ..SheetField::default()
        });
        if self.targets.len() > 1 {
            let choices =
                self.targets.iter().map(|target| SheetChoice { value: format!("{}/{}", target.user_id, target.calendar_id), words: target.words.clone() }).collect();
            let chosen = self.targets.get(self.target).map(|target| format!("{}/{}", target.user_id, target.calendar_id)).unwrap_or_default();
            fields.push(choice("target", IMPORT_TO, &chosen, choices));
        }
    }
}

fn section(title: &str, detail: &str) -> SheetField {
    SheetField { key: format!("section:{title}"), kind: "section".into(), title: title.into(), detail: detail.into(), enabled: true, ..SheetField::default() }
}

fn text(key: &str, title: &str, value: &str, limit: usize, enabled: bool) -> SheetField {
    SheetField {
        key: key.into(),
        kind: "text".into(),
        title: title.into(),
        value: value.into(),
        enabled,
        limit: u32::try_from(limit).unwrap_or(u32::MAX),
        ..SheetField::default()
    }
}

fn choice(key: &str, title: &str, value: &str, choices: Vec<SheetChoice>) -> SheetField {
    SheetField { key: key.into(), kind: "choice".into(), title: title.into(), value: value.into(), enabled: true, choices, ..SheetField::default() }
}

fn info(key: &str, title: &str, value: &str) -> SheetField {
    SheetField { key: key.into(), kind: "info".into(), title: title.into(), value: value.into(), ..SheetField::default() }
}

/// Proton's colours as dots, the chosen one first where it is not among them.
fn colours(chosen: &str, enabled: bool) -> SheetField {
    let mut all: Vec<String> = CALENDAR_COLOURS.iter().map(|colour| (*colour).to_owned()).collect();
    if !chosen.is_empty() && !all.iter().any(|colour| colour.eq_ignore_ascii_case(chosen)) {
        all.insert(0, chosen.to_owned());
    }
    let choices = all.into_iter().map(|hex| SheetChoice { words: format!("{COLOUR} {hex}"), value: hex }).collect();
    SheetField { key: "colour".into(), kind: "colours".into(), title: COLOUR.into(), value: chosen.into(), enabled, choices, ..SheetField::default() }
}

/// Reminders as a sheet's or a card's rows: each one's time among the form's choices, and whether by email.
pub fn reminder_rows(rows: &[Reminder], all_day: bool, clock: &dyn Fn(Time) -> String) -> Vec<SheetReminder> {
    rows.iter()
        .map(|row| SheetReminder { value: row.minutes_before.to_string(), email: row.by_email, choices: reminder_choices(row.minutes_before, all_day, clock), said: REMINDER.into() })
        .collect()
}

fn reminders(key: &str, rows: &[Reminder], all_day: bool, clock: &dyn Fn(Time) -> String) -> SheetField {
    SheetField {
        key: key.into(),
        kind: "reminders".into(),
        enabled: true,
        reminders: reminder_rows(rows, all_day, clock),
        kinds: REMINDER_KINDS.iter().enumerate().map(|(at, words)| SheetChoice { value: at.to_string(), words: (*words).to_owned() }).collect(),
        add: ADD_NOTIFICATION.into(),
        remove: REMOVE_REMINDER.into(),
        ..SheetField::default()
    }
}

/// The colour a new calendar starts with: one of Proton's, as the web calendar picks one at random
/// (`getRandomAccentColor`), from `seed`.
pub fn colour_for(seed: u64) -> String {
    let at = usize::try_from(seed % CALENDAR_COLOURS.len() as u64).unwrap_or(0);
    CALENDAR_COLOURS[at].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(time: Time) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn accounts() -> Vec<Account> {
        vec![Account { user_id: "a".into(), label: "Jane".into() }, Account { user_id: "b".into(), label: "John".into() }]
    }

    #[test]
    fn new_calendar_asks_a_name_and_says_the_account_with_two() {
        let mut form = Form::new(Kind::NewCalendar);
        form.accounts = accounts();
        let sheet = form.sheet(7, &clock);
        assert_eq!((sheet.title.as_str(), sheet.action.as_str(), sheet.session), ("New Calendar", "Create", 7));
        let keys: Vec<&str> = sheet.fields.iter().map(|field| field.key.as_str()).collect();
        assert_eq!(keys, ["account", "name", "description", "section:Colour", "colour"]);
        assert!(!sheet.ready, "no name yet");
        assert_eq!(form.check(), Err(NEEDS_NAME.to_owned()));
        assert!(form.set("account", "b"), "another account");
        form.set("name", "Lab");
        assert!(form.sheet(7, &clock).ready);
        form.limit = Some("You have reached the maximum number of calendars".into());
        let sheet = form.sheet(7, &clock);
        assert!(!sheet.ready && sheet.banner.is_some(), "the plan's limit stops it and says why");
        form.accounts.truncate(1);
        assert!(form.sheet(7, &clock).fields.iter().all(|field| field.key != "account"), "one account: no row for it");
    }

    #[test]
    fn subscribe_reads_a_webcal_address_and_a_refusal_goes_once_it_changes() {
        let mut form = Form::new(Kind::Subscribe);
        form.url = "webcal://example.org/lab.ics".into();
        assert!(form.check().is_ok());
        form.banner = Some("Invalid URL".into());
        assert_eq!(form.sheet(1, &clock).banner.as_deref(), Some("Invalid URL"));
        form.set("url", "https://example.org/other.ics");
        assert_eq!(form.sheet(1, &clock).banner, None);
        assert_eq!(form.sheet(1, &clock).about, SUBSCRIBE_ABOUT);
    }

    /// "Show others when I'm busy" is a switch for every kind of calendar, on a plan with busy slots only: hidden, not
    /// greyed, on one without, and a Save that leaves it as it was changes nothing.
    #[test]
    fn show_others_when_busy_is_offered_on_a_plan_with_busy_slots_only() {
        let calendar = CalendarInfo {
            id: "c".into(),
            name: "Work".into(),
            color: "#3CBB3A".into(),
            kind: CalendarKind::Mine,
            email: "a@example.com".into(),
            owner: String::new(),
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable: true,
            disabled: false,
        };
        let details = CalendarDetails { event_minutes: 30, timed_reminders: vec![], all_day_reminders: vec![], shows_busy: Some(false) };
        let mut free = Form::new(Kind::Settings);
        free.fill_settings(calendar.clone(), Some(details.clone()), false);
        assert!(free.sheet(1, &clock).fields.iter().all(|field| field.key != "busy"), "no trace on a free plan");
        assert_eq!(free.change().shows_busy, None);
        let mut paid = Form::new(Kind::Settings);
        paid.fill_settings(calendar, Some(details), true);
        let sheet = paid.sheet(1, &clock);
        let switch = sheet.fields.iter().find(|field| field.key == "busy").expect("the switch");
        assert_eq!((switch.kind.as_str(), switch.title.as_str(), switch.value.as_str()), ("switch", cera_calendar::busy::SHOW_OTHERS, "false"));
        assert_eq!(switch.detail, cera_calendar::busy::SHOW_OTHERS_ABOUT);
        assert!(!paid.changed());
        paid.set("busy", "true");
        assert!(paid.changed(), "Save has something to send");
        assert_eq!(paid.change().shows_busy, Some(true));
        assert_eq!(paid.sheet(1, &clock).fields.iter().find(|field| field.key == "busy").map(|field| field.value.as_str()), Some("true"));
    }

    #[test]
    fn settings_offer_what_the_kind_keeps_and_a_save_of_nothing_changes_nothing() {
        let calendar = CalendarInfo {
            id: "c".into(),
            name: "Holidays in Denmark".into(),
            color: "#3CBB3A".into(),
            kind: CalendarKind::Holidays,
            email: "a@example.com".into(),
            owner: String::new(),
            shown_at_proton: true,
            member_id: "m".into(),
            description: String::new(),
            writable: false,
            disabled: false,
        };
        let details = CalendarDetails { event_minutes: 30, timed_reminders: vec![], all_day_reminders: vec![Reminder { minutes_before: 900, by_email: false }], shows_busy: None };
        let mut form = Form::new(Kind::Settings);
        form.fill_settings(calendar, Some(details), false);
        assert!(!form.changed());
        let sheet = form.sheet(2, &clock);
        assert_eq!(sheet.title, "Holidays in Denmark Settings");
        let name = sheet.fields.iter().find(|field| field.key == "name").expect("its name");
        assert!(!name.enabled, "a holiday calendar's name is Proton's");
        assert!(sheet.fields.iter().all(|field| field.key != "length" && field.key != "timed"));
        let all_day = sheet.fields.iter().find(|field| field.key == "all-day").expect("its notifications");
        assert_eq!(all_day.reminders[0].choices.iter().find(|choice| choice.value == "900").map(|choice| choice.words.as_str()), Some("1 day before at 09:00"));
        assert!(sheet.fields.iter().any(|field| field.kind == "section" && field.title == NOTIFICATIONS), "its only notifications, named so");
        form.add_reminder("all-day");
        assert!(form.changed());
        form.remove_reminder("all-day", 1);
        form.set_reminder("all-day", 0, "-540", true);
        assert_eq!(form.all_day, [Reminder { minutes_before: -540, by_email: true }]);
        let change = form.change();
        assert_eq!((change.event_minutes, change.timed_reminders.as_ref()), (None, None), "what the kind keeps Proton's is not sent");
    }

    #[test]
    fn an_import_is_ready_once_its_file_reads() {
        let mut form = Form::new(Kind::Import);
        form.targets = vec![
            Target { user_id: "a".into(), calendar_id: "c1".into(), words: "Work".into() },
            Target { user_id: "b".into(), calendar_id: "c2".into(), words: "Home".into() },
        ];
        let sheet = form.sheet(3, &clock);
        assert_eq!(sheet.about, crate::calendar::IMPORT_ABOUT);
        assert!(!sheet.ready);
        assert_eq!(sheet.fields[0].detail, NO_FILE);
        assert!(form.set("target", "b/c2"), "the other account: the file is read again for it");
        form.file = Some(("lab.ics".into(), Vec::new()));
        form.read = Some(Err(unreadable("lab.ics", "No events")));
        let sheet = form.sheet(3, &clock);
        assert!(!sheet.ready && sheet.fields[0].value.is_empty(), "a refused file is let go");
    }
}
