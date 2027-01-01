//! The booking pages' words and rules, and the page's dialog as the core holds it for the Mac (DESIGN.md, "Booking
//! pages"; `crate::booking` is what Proton is asked): the Booking Pages section's headings and rows, a page's menu, the
//! questions and toasts, and the dialog's fields in order, its choices, its weekly times, what it checks before it saves
//! and what it saves. GNOME's dialog reads the words and the rules from here and draws them with its own widgets; the
//! Mac draws the sheet this makes (`cera_wire::calendar::CalendarSheet`). Nothing here asks Proton.

use cera_calendar::view::DateNames;
use cera_wire::calendar::{CalendarSheet, SheetChoice, SheetField, SheetTime, SheetTimes};
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;

use crate::booking::{BookingDetails, BookingFields, BookingPage, DEFAULT_LENGTH, LENGTHS, MayMake, MinimumNotice};
use crate::calendar::{CalendarInfo, CalendarKind};

// The words of the section, its rows and its menu.

pub const SECTION: &str = "Booking Pages";
pub const NEW: &str = "New Booking Page…";
pub const COPY_LINK: &str = "Copy Booking Link";
pub const EDIT: &str = "Edit Booking Page…";
pub const DELETE: &str = "Delete Booking Page…";
/// The page's Delete, its row's menu's act and the edit sheet's field of kind `delete`.
pub const DELETE_ACT: &str = "delete-booking-page";
pub const LINK_COPIED: &str = "Link copied to clipboard";
pub const UNVERIFIED: &str = "Its signatures could not be verified";
pub const NEEDS_CALENDAR: &str = "A booking page needs a calendar of your own";
pub const DELETED: &str = "Booking page deleted";
/// The mark on an event booked through a page, as a screen reader and a tooltip name it.
pub const BOOKED: &str = "Booked";

/// The section's heading: "Booking Pages", and with several accounts "Booking Pages · Work".
pub fn heading(account: Option<&str>) -> String {
    match account {
        Some(account) => format!("{SECTION} · {account}"),
        None => SECTION.to_owned(),
    }
}

/// What a page's row says to a screen reader: "Intro call, booking page, in Work".
pub fn row_spoken(page: &BookingPage, calendar: Option<&CalendarInfo>) -> String {
    let place = calendar.map_or_else(String::new, |calendar| format!(", in {}", calendar.name));
    format!("{}, booking page{place}", page.name())
}

/// What a booked event's card says: the page it was booked through, by name where it is known.
pub fn booked_words(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Booked through your booking page “{name}”"),
        None => "Booked through your booking page".to_owned(),
    }
}

/// Delete Booking Page…'s question: its heading and its body (the buttons are Cancel and Delete).
pub fn delete_question(page: &BookingPage) -> (String, String) {
    ("Delete Booking Page?".to_owned(), format!("“{}” will be deleted. Previously booked events won’t be deleted.", page.name()))
}

pub fn not_read(name: &str, problem: &str) -> String {
    format!("“{name}” could not be read: {problem}")
}

pub fn not_deleted(problem: &str) -> String {
    format!("The booking page could not be deleted: {problem}")
}

pub fn saved_said(name: &str) -> String {
    format!("Saved “{name}”")
}

pub fn not_saved_said(name: &str, problem: &str) -> String {
    format!("“{name}” could not be saved: {problem}")
}

// The dialog's words.

pub const NEW_TITLE: &str = "New Booking Page";
pub const CREATE: &str = "Create";
pub const CREATING: &str = "Creating…";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving…";
pub const CANCEL: &str = "Cancel";
pub const TITLE: &str = "Title";
pub const DESCRIPTION: &str = "Description";
pub const LOCATION: &str = "Location";
pub const MEET: &str = "Proton Meet Link";
pub const MEET_ABOUT: &str = "Each booking gets its own meeting link";
pub const BOOKING: &str = "Booking";
pub const CALENDAR: &str = "Calendar";
pub const STAYS: &str = "A booking page stays in the calendar it was made in";
pub const LENGTH: &str = "Length";
pub const NOTICE: &str = "Minimum Notice";
pub const TIMES: &str = "Available Times";
pub const ADD_TIME: &str = "Add Time";
pub const REMOVE_TIME: &str = "Remove Time";
pub const TO: &str = "to";
pub const DAY: &str = "Day";
pub const FROM: &str = "From";
pub const CONFLICTS: &str = "Check for Conflicts";
pub const CONFLICTS_ABOUT: &str = "Times busy in these calendars are not offered";
pub const DATES_ABOUT: &str = "On these dates, as the page was made: Cera keeps them as they are";
pub const UNSIGNED: &str = "This page’s signatures could not be verified: saving signs it again";
/// The day's end, which an end of time may be and a start may not.
pub const END_OF_DAY: &str = "End of Day";

/// A length of a booked meeting, in words.
pub fn length_words(minutes: i64) -> String {
    format!("{minutes} minutes")
}

/// "Every week, in Europe/Copenhagen", as Proton names the zone.
pub fn weekly_about(zone: &str) -> String {
    format!("Every week, in {}", cera_calendar::zones::proton_zone(zone))
}

/// Whether the section shows for an account: it has pages, or may make one.
pub fn shows(pages: &[BookingPage], may: &MayMake) -> bool {
    !pages.is_empty() || *may == MayMake::Yes
}

/// One account's booking pages as the sidebar lists them: what the core read of Proton once, kept a few minutes.
#[derive(Clone)]
pub struct AccountPages {
    pub user_id: String,
    /// The account's label, said in the section's heading where several are open.
    pub label: String,
    pub pages: Vec<BookingPage>,
    pub may: MayMake,
    pub calendars: Vec<CalendarInfo>,
}

/// A page's act in its row's menu, as the sidebar says it.
pub const ACTS: [(&str, &str); 3] = [("copy-booking-link", COPY_LINK), ("edit-booking-page", EDIT), (DELETE_ACT, DELETE)];

/// The sidebar's rows for the booking pages, under the calendars: for each account that has pages or may make one a
/// heading (with New Booking Page… where it may) and a row for each page, in its calendar's colour; where the
/// signatures of a page do not hold it says so. `several` names the account in the heading.
pub fn rows(accounts: &[AccountPages], several: bool) -> Vec<cera_wire::calendar::CalendarRow> {
    use cera_wire::calendar::{CalendarAct, CalendarRow};
    let mut rows = Vec::new();
    for account in accounts.iter().filter(|account| shows(&account.pages, &account.may)) {
        let user = &account.user_id;
        let name = heading(several.then_some(account.label.as_str()));
        rows.push(CalendarRow {
            key: format!("bookings:{user}"),
            kind: "booking-heading".into(),
            spoken: name.clone(),
            name,
            account: Some(user.clone()),
            menu: if account.may == MayMake::Yes { vec![CalendarAct { title: NEW.into(), act: "new-booking-page".into(), served: true }] } else { Vec::new() },
            ..CalendarRow::default()
        });
        for page in &account.pages {
            let calendar = account.calendars.iter().find(|calendar| calendar.id == page.calendar_id);
            let mut spoken = row_spoken(page, calendar);
            if !page.verified {
                spoken = format!("{spoken}. {UNVERIFIED}");
            }
            rows.push(CalendarRow {
                key: format!("booking:{user}/{}", page.id),
                kind: "booking".into(),
                name: page.name().to_owned(),
                account: Some(user.clone()),
                calendar: Some(format!("{user}/{}", page.id)),
                colour: calendar.map(|calendar| calendar.color.clone()),
                mark: (!page.verified).then(|| "unverified".to_owned()),
                spoken,
                menu: ACTS.iter().map(|(act, title)| CalendarAct { title: (*title).into(), act: (*act).into(), served: true }).collect(),
                ..CalendarRow::default()
            });
        }
    }
    rows
}

/// The account a New Booking Page… made from Go To is made in: that of the calendar chosen last where it may make one,
/// else the first account (by ID) that may; none where none may (the web calendar's upgrade words,
/// [`crate::booking::UPGRADE_FOR_BOOKINGS`]).
pub fn account_for_new<'a>(chosen: Option<&'a str>, accounts: &'a [(String, MayMake)]) -> Option<&'a str> {
    let may = |user: &str| accounts.iter().any(|(each, may)| each == user && *may == MayMake::Yes);
    chosen.filter(|user| may(user)).or_else(|| {
        let mut users: Vec<&str> = accounts.iter().filter(|(_, may)| *may == MayMake::Yes).map(|(user, _)| user.as_str()).collect();
        users.sort_unstable();
        users.first().copied()
    })
}

// The rules of the dialog.

/// The calendars a booking can appear in: the person's own, writable and not disabled (the web form's
/// `useWriteableCalendars({ canBeDisabled: false, canBeShared: false })`).
pub fn homes(calendars: &[CalendarInfo]) -> Vec<CalendarInfo> {
    calendars.iter().filter(|calendar| calendar.kind == CalendarKind::Mine && calendar.writable && !calendar.disabled).cloned().collect()
}

/// The calendars whose events can make a time busy: every one the person sees, shared with them or subscribed to
/// included, but not the disabled ones or the holiday calendars, in the sidebar's order (the web form's
/// `availabilityCalendars`). Proton computes the busy times from the page's `ConflictCalendarIDs`, so no request is
/// involved in offering more of them.
pub fn conflict_candidates(calendars: &[CalendarInfo]) -> Vec<CalendarInfo> {
    calendars.iter().filter(|calendar| calendar.kind != CalendarKind::Holidays && !calendar.disabled).cloned().collect()
}

/// The ids to save as the calendars checked for conflicts: those switched on among the `offered`, then the ones the page
/// already had that are not offered (a calendar since disabled, or one the list does not hold), which Cera leaves as the
/// page has them.
pub fn conflict_ids(offered: &[(String, bool)], page_had: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = offered.iter().filter(|(_, on)| *on).map(|(id, _)| id.clone()).collect();
    ids.extend(page_had.iter().filter(|id| !offered.iter().any(|(offered, _)| offered == *id)).cloned());
    ids
}

/// The days of the week from `start`, as the person's weeks run.
pub fn weekdays(start: Weekday) -> Vec<Weekday> {
    (0..7).map(|offset| start.wrapping_add(offset)).collect()
}

/// The quarters of an hour a time may start and end at: the day's 96, and its end (24:00) for an end.
pub const QUARTERS: u32 = 96;

/// The web calendar's first times: the working days from 9:00 to 17:00, in quarters.
pub const FIRST_FROM: u32 = 36;
pub const FIRST_TO: u32 = 68;

/// A quarter of an hour's place in the day as the desktop's clock shows it: "09:15"; the day's end "End of Day".
pub fn quarter_words(quarter: u32, clock: &dyn Fn(Time) -> String) -> String {
    if quarter >= QUARTERS {
        return END_OF_DAY.to_owned();
    }
    clock(quarter_time(quarter))
}

pub fn quarter_time(quarter: u32) -> Time {
    Time::new(i8::try_from(quarter / 4).unwrap_or(0), i8::try_from((quarter % 4) * 15).unwrap_or(0), 0, 0).unwrap_or(Time::midnight())
}

/// The first day of this week in `zone` as the person's weeks start (`today` the day it is there).
pub fn week_first(start: Weekday, today: Date) -> Date {
    let back = (today.weekday().to_monday_zero_offset() - start.to_monday_zero_offset()).rem_euclid(7);
    today.checked_sub(jiff::Span::new().days(i64::from(back))).unwrap_or(today)
}

/// A weekly time as a range in the week from `first`, seconds since the Unix epoch: the page's slots repeat each week
/// from it.
pub fn weekly_range(zone: &TimeZone, first: Date, start: Weekday, (day, from, to): (Weekday, u32, u32)) -> Option<(i64, i64)> {
    let offset = (day.to_monday_zero_offset() - start.to_monday_zero_offset()).rem_euclid(7);
    let date = first.checked_add(jiff::Span::new().days(i64::from(offset))).ok()?;
    let at = |quarter: u32| -> Option<i64> {
        let (day, time) = if quarter >= QUARTERS { (date.tomorrow().ok()?, Time::midnight()) } else { (date, quarter_time(quarter)) };
        Some(day.to_datetime(time).to_zoned(zone.clone()).ok()?.timestamp().as_second())
    };
    Some((at(from)?, at(to)?))
}

/// A range read back as its day and quarters of an hour in `zone`.
pub fn weekly_of(zone: &TimeZone, (start, end): (i64, i64)) -> Option<(Weekday, u32, u32)> {
    let quarter = |seconds: i64| -> Option<(Date, Weekday, u32)> {
        let at = jiff::Timestamp::from_second(seconds).ok()?.to_zoned(zone.clone());
        Some((at.date(), at.weekday(), u32::try_from(at.hour()).ok()? * 4 + u32::try_from(at.minute()).ok()? / 15))
    };
    let (date, day, from) = quarter(start)?;
    let (end_date, _, to) = quarter(end)?;
    // A time to midnight ends the day.
    let to = if end_date > date && to == 0 { QUARTERS } else { to };
    Some((day, from, to))
}

/// A single date's range as words: "Tue 5 Jan, 09:00 to 12:00".
pub fn dated_words(zone: &TimeZone, (start, end): (i64, i64), names: &DateNames, clock: &dyn Fn(Time) -> String) -> String {
    let at = |seconds: i64| jiff::Timestamp::from_second(seconds).map(|at| at.to_zoned(zone.clone())).ok();
    match (at(start), at(end)) {
        (Some(start), Some(end)) => format!("{}, {} to {}", names.short_day(start.date(), false), clock(start.time()), clock(end.time())),
        _ => String::new(),
    }
}

/// The lengths a page may have: Proton's, with the page's own where it is none of them.
pub fn lengths_with(now: i64) -> Vec<i64> {
    let mut lengths = LENGTHS.to_vec();
    if !lengths.contains(&now) {
        lengths.push(now);
        lengths.sort_unstable();
    }
    lengths
}

/// One weekly time of the dialog: a day and the quarters of an hour it runs from and to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weekly {
    pub day: Weekday,
    pub from: u32,
    pub to: u32,
}

/// The page's dialog: New Booking Page, or a page's own, as the core holds it between the app's changes.
pub struct Form {
    pub user_id: String,
    /// The account's calendars, as the sidebar lists them.
    calendars: Vec<CalendarInfo>,
    /// The page being changed, as Proton gave it; none for a new one.
    pub editing: Option<BookingDetails>,
    homes: Vec<CalendarInfo>,
    home: usize,
    title: String,
    description: String,
    location: String,
    meet: bool,
    lengths: Vec<i64>,
    length: usize,
    notice: MinimumNotice,
    weekly: bool,
    zone_name: String,
    times: Vec<Weekly>,
    /// A page of single dates keeps its dates as they are.
    kept_ranges: Vec<(i64, i64)>,
    candidates: Vec<(CalendarInfo, bool)>,
    kept_conflicts: Vec<String>,
    week_start: Weekday,
    /// What the last Save was refused for, shown above the fields.
    pub banner: Option<String>,
}

impl Form {
    /// The dialog for a new page, or for the page `details` as Proton keeps it; `zone` is the person's own (a new page's
    /// times are in it, a page's own zone is its first slot's). Refused, in the web calendar's words, where the account
    /// has no calendar a booking can appear in.
    pub fn new(user_id: &str, calendars: Vec<CalendarInfo>, details: Option<BookingDetails>, zone: &str, week_start: Weekday) -> Result<Self, &'static str> {
        let homes = homes(&calendars);
        if homes.is_empty() {
            return Err(NEEDS_CALENDAR);
        }
        let fields = details.as_ref().map(BookingFields::of);
        let zone_name = fields.as_ref().map_or_else(|| zone.to_owned(), |fields| fields.timezone.clone());
        let zone_now = TimeZone::get(&zone_name).unwrap_or(TimeZone::UTC);
        let weekly = fields.as_ref().is_none_or(|fields| fields.weekly);
        let times = match (&fields, weekly) {
            (Some(fields), true) => fields.ranges.iter().filter_map(|range| weekly_of(&zone_now, *range)).map(|(day, from, to)| Weekly { day, from, to }).collect(),
            (None, _) => weekdays(week_start)
                .into_iter()
                .filter(|day| !matches!(day, Weekday::Saturday | Weekday::Sunday))
                .map(|day| Weekly { day, from: FIRST_FROM, to: FIRST_TO })
                .collect(),
            (Some(_), false) => Vec::new(),
        };
        let length_now = fields.as_ref().map_or(DEFAULT_LENGTH, |fields| fields.length);
        let lengths = lengths_with(length_now);
        let kept_conflicts = fields.as_ref().map(|fields| fields.conflict_calendars.clone()).unwrap_or_default();
        let candidates: Vec<(CalendarInfo, bool)> = conflict_candidates(&calendars)
            .into_iter()
            .map(|calendar| {
                let on = kept_conflicts.contains(&calendar.id);
                (calendar, on)
            })
            .collect();
        let home = fields.as_ref().and_then(|fields| homes.iter().position(|calendar| calendar.id == fields.calendar_id)).unwrap_or(0);
        Ok(Self {
            user_id: user_id.to_owned(),
            title: fields.as_ref().map(|fields| fields.title.clone()).unwrap_or_default(),
            description: fields.as_ref().map(|fields| fields.description.clone()).unwrap_or_default(),
            location: fields.as_ref().map(|fields| fields.location.clone()).unwrap_or_default(),
            meet: fields.as_ref().is_none_or(|fields| fields.with_meet_link),
            length: lengths.iter().position(|minutes| *minutes == length_now).unwrap_or(0),
            lengths,
            notice: fields.as_ref().map_or(MinimumNotice::Off, |fields| fields.minimum_notice),
            weekly,
            zone_name,
            times,
            kept_ranges: fields.as_ref().map(|fields| fields.ranges.clone()).unwrap_or_default(),
            candidates,
            kept_conflicts,
            week_start,
            banner: None,
            homes,
            home,
            calendars,
            editing: details,
        })
    }

    /// A text typed, a switch or a choice made: false where the field is not one (or its value not one of its choices).
    pub fn set(&mut self, field: &str, value: &str) -> bool {
        self.banner = None;
        match field {
            "title" => self.title = value.to_owned(),
            "description" => self.description = value.to_owned(),
            "location" => self.location = value.to_owned(),
            "meet" => self.meet = value == "true",
            "calendar" if self.editing.is_none() => match self.homes.iter().position(|calendar| calendar.id == value) {
                Some(at) => self.home = at,
                None => return false,
            },
            "length" => match value.parse::<i64>().ok().and_then(|minutes| self.lengths.iter().position(|each| *each == minutes)) {
                Some(at) => self.length = at,
                None => return false,
            },
            "notice" => match MinimumNotice::ALL.iter().find(|notice| notice_value(**notice) == value) {
                Some(notice) => self.notice = *notice,
                None => return false,
            },
            _ => {
                let Some(id) = field.strip_prefix("conflict:") else { return false };
                let Some(candidate) = self.candidates.iter_mut().find(|(calendar, _)| calendar.id == id) else { return false };
                candidate.1 = value == "true";
            }
        }
        true
    }

    /// Add Time: another weekly time, the first the dialog offers.
    pub fn add_time(&mut self) {
        self.banner = None;
        if self.weekly {
            self.times.push(Weekly { day: weekdays(self.week_start)[0], from: FIRST_FROM, to: FIRST_TO });
        }
    }

    pub fn remove_time(&mut self, at: usize) {
        self.banner = None;
        if at < self.times.len() {
            self.times.remove(at);
        }
    }

    /// The weekly time `at` set to `day` (a weekday's number from Monday, 0 to 6), `from` and `to` (quarters).
    pub fn set_time(&mut self, at: usize, day: &str, from: &str, to: &str) {
        self.banner = None;
        let (Some(time), Ok(day), Ok(from), Ok(to)) = (self.times.get_mut(at), day.parse::<i8>(), from.parse::<u32>(), to.parse::<u32>()) else { return };
        if let Ok(day) = Weekday::from_monday_zero_offset(day) {
            *time = Weekly { day, from: from.min(QUARTERS - 1), to: to.min(QUARTERS) };
        }
    }

    pub fn weekly_times(&self) -> &[Weekly] {
        &self.times
    }

    /// The page as it would be saved, with `today` the day it is in the page's zone.
    pub fn fields(&self, today: Date) -> BookingFields {
        let zone = TimeZone::get(&self.zone_name).unwrap_or(TimeZone::UTC);
        let ranges = if self.weekly {
            let first = week_first(self.week_start, today);
            self.times.iter().filter_map(|time| weekly_range(&zone, first, self.week_start, (time.day, time.from, time.to))).collect()
        } else {
            self.kept_ranges.clone()
        };
        let offered: Vec<(String, bool)> = self.candidates.iter().map(|(calendar, on)| (calendar.id.clone(), *on)).collect();
        BookingFields {
            calendar_id: match &self.editing {
                Some(details) => details.page.calendar_id.clone(),
                None => self.homes.get(self.home).map(|calendar| calendar.id.clone()).unwrap_or_default(),
            },
            title: self.title.trim().to_owned(),
            description: self.description.trim().to_owned(),
            location: self.location.trim().to_owned(),
            with_meet_link: self.meet,
            timezone: self.zone_name.clone(),
            weekly: self.weekly,
            length: self.lengths.get(self.length).copied().unwrap_or(DEFAULT_LENGTH),
            ranges,
            minimum_notice: self.notice,
            conflict_calendars: conflict_ids(&offered, &self.kept_conflicts),
        }
    }

    /// The day it is in the page's zone now.
    pub fn today(&self) -> Date {
        let zone = TimeZone::get(&self.zone_name).unwrap_or(TimeZone::UTC);
        jiff::Zoned::now().with_time_zone(zone).date()
    }

    /// Why the page cannot be saved as it is, in the web calendar's words; none when it can.
    pub fn problem(&self) -> Option<String> {
        self.fields(self.today()).problem()
    }

    /// The sheet the app draws. `names` are the days' and months' in the person's language, `clock` writes a time as the
    /// person's clock does.
    pub fn sheet(&self, session: u64, names: &DateNames, clock: &dyn Fn(Time) -> String) -> CalendarSheet {
        let mut fields = vec![text("title", TITLE, &self.title), text("description", DESCRIPTION, &self.description)];
        fields.push(section(LOCATION, ""));
        fields.push(switch("meet", MEET, MEET_ABOUT, self.meet));
        if !self.meet {
            fields.push(text("location", LOCATION, &self.location));
        }
        fields.push(section(BOOKING, ""));
        let calendars = self.homes.iter().map(|calendar| SheetChoice { value: calendar.id.clone(), words: calendar.name.clone() }).collect();
        let mut calendar = choice("calendar", CALENDAR, self.homes.get(self.home).map_or("", |calendar| calendar.id.as_str()), calendars);
        if self.editing.is_some() {
            // Proton keeps a page in the calendar it was made in.
            calendar.enabled = false;
            STAYS.clone_into(&mut calendar.detail);
        }
        fields.push(calendar);
        let lengths = self.lengths.iter().map(|minutes| SheetChoice { value: minutes.to_string(), words: length_words(*minutes) }).collect();
        fields.push(choice("length", LENGTH, &self.lengths.get(self.length).copied().unwrap_or(DEFAULT_LENGTH).to_string(), lengths));
        let notices = MinimumNotice::ALL.iter().map(|notice| SheetChoice { value: notice_value(*notice).to_owned(), words: notice.label().to_owned() }).collect();
        fields.push(choice("notice", NOTICE, notice_value(self.notice), notices));
        if self.weekly {
            fields.push(section(TIMES, &weekly_about(&self.zone_name)));
            fields.push(self.times_field(names, clock));
        } else {
            fields.push(section(TIMES, DATES_ABOUT));
            let zone = TimeZone::get(&self.zone_name).unwrap_or(TimeZone::UTC);
            for (at, range) in self.kept_ranges.iter().enumerate() {
                fields.push(info(&format!("date:{at}"), &dated_words(&zone, *range, names, clock)));
            }
        }
        fields.push(section(CONFLICTS, CONFLICTS_ABOUT));
        for (calendar, on) in &self.candidates {
            fields.push(switch(&format!("conflict:{}", calendar.id), &calendar.name, "", *on));
        }
        if self.editing.is_some() {
            // Delete Booking Page… in the dialog, as GNOME's dialog has it at its foot: the app asks first, as the
            // row's menu does (`delete_question`).
            fields.push(SheetField { key: DELETE_ACT.into(), kind: "delete".into(), title: DELETE.into(), enabled: true, ..SheetField::default() });
        }
        let heading = self.editing.as_ref().map_or_else(|| NEW_TITLE.to_owned(), |details| details.page.name().to_owned());
        let unsigned = self.editing.as_ref().is_some_and(|details| !details.page.verified || !details.slots_verified);
        CalendarSheet {
            session,
            title: heading,
            about: String::new(),
            action: if self.editing.is_some() { SAVE } else { CREATE }.to_owned(),
            cancel: CANCEL.to_owned(),
            fields,
            banner: self.banner.clone().or_else(|| unsigned.then(|| UNSIGNED.to_owned())),
            ready: true,
        }
    }

    /// The action's words while Proton is asked.
    pub fn working(&self) -> &'static str {
        if self.editing.is_some() { SAVING } else { CREATING }
    }

    fn times_field(&self, names: &DateNames, clock: &dyn Fn(Time) -> String) -> SheetField {
        let days: Vec<SheetChoice> = weekdays(self.week_start)
            .into_iter()
            .map(|day| SheetChoice { value: day.to_monday_zero_offset().to_string(), words: names.weekdays[usize::from(day.to_monday_zero_offset().unsigned_abs())].clone() })
            .collect();
        let ends: Vec<SheetChoice> = (0..=QUARTERS).map(|quarter| SheetChoice { value: quarter.to_string(), words: quarter_words(quarter, clock) }).collect();
        let starts = ends[..QUARTERS as usize].to_vec();
        SheetField {
            key: "times".into(),
            kind: "times".into(),
            title: TIMES.into(),
            enabled: true,
            times: Some(SheetTimes {
                days,
                starts,
                ends,
                rows: self
                    .times
                    .iter()
                    .map(|time| SheetTime {
                        day: time.day.to_monday_zero_offset().to_string(),
                        from: time.from.to_string(),
                        to: time.to.to_string(),
                        said: format!("{}, {} {TO} {}", names.weekday_name(time.day), quarter_words(time.from, clock), quarter_words(time.to, clock)),
                    })
                    .collect(),
                add: ADD_TIME.into(),
                remove: REMOVE_TIME.into(),
                to: TO.into(),
                day: DAY.into(),
                from: FROM.into(),
            }),
            ..SheetField::default()
        }
    }

    /// The account's calendars, for the dialog's owner to keep.
    pub fn calendars(&self) -> &[CalendarInfo] {
        &self.calendars
    }
}

/// A minimum notice as the sheet names it.
fn notice_value(notice: MinimumNotice) -> &'static str {
    match notice {
        MinimumNotice::Off => "off",
        MinimumNotice::TwoHours => "two-hours",
        MinimumNotice::FortyEightHours => "forty-eight-hours",
        MinimumNotice::NotSameDay => "not-same-day",
    }
}

fn section(title: &str, detail: &str) -> SheetField {
    SheetField { key: format!("section:{title}"), kind: "section".into(), title: title.into(), detail: detail.into(), enabled: true, ..SheetField::default() }
}

fn text(key: &str, title: &str, value: &str) -> SheetField {
    SheetField { key: key.into(), kind: "text".into(), title: title.into(), value: value.into(), enabled: true, ..SheetField::default() }
}

fn choice(key: &str, title: &str, value: &str, choices: Vec<SheetChoice>) -> SheetField {
    SheetField { key: key.into(), kind: "choice".into(), title: title.into(), value: value.into(), enabled: true, choices, ..SheetField::default() }
}

fn switch(key: &str, title: &str, detail: &str, on: bool) -> SheetField {
    SheetField { key: key.into(), kind: "switch".into(), title: title.into(), detail: detail.into(), value: on.to_string(), enabled: true, ..SheetField::default() }
}

fn info(key: &str, value: &str) -> SheetField {
    SheetField { key: key.into(), kind: "info".into(), value: value.into(), enabled: true, ..SheetField::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn calendar(id: &str, kind: CalendarKind, writable: bool, disabled: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.to_owned(),
            name: id.to_owned(),
            color: "#273EB2".to_owned(),
            kind,
            email: "a@example.org".to_owned(),
            owner: "a@example.org".to_owned(),
            shown_at_proton: true,
            member_id: String::new(),
            description: String::new(),
            writable,
            disabled,
        }
    }

    fn list() -> Vec<CalendarInfo> {
        vec![
            calendar("mine", CalendarKind::Mine, true, false),
            calendar("mine-off", CalendarKind::Mine, true, true),
            calendar("shared", CalendarKind::Shared, true, false),
            calendar("feed", CalendarKind::Subscribed, false, false),
            calendar("days", CalendarKind::Holidays, false, false),
        ]
    }

    fn clock(time: Time) -> String {
        time.strftime("%H:%M").to_string()
    }

    /// Bookings appear in the person's own writable calendars; conflicts are checked against every calendar they see
    /// but the disabled and the holidays, in the sidebar's order, and what a page already checks is kept (as the web
    /// form's calendar field has it).
    #[test]
    fn bookings_go_to_own_calendars_and_conflicts_come_from_every_visible_one() {
        let list = list();
        let ids = |calendars: Vec<CalendarInfo>| calendars.into_iter().map(|calendar| calendar.id).collect::<Vec<_>>();
        assert_eq!(ids(homes(&list)), ["mine"], "own, writable, not disabled: never shared, subscribed or holidays");
        assert_eq!(ids(conflict_candidates(&list)), ["mine", "shared", "feed"], "shared and subscribed too, in order, not disabled or holidays");

        let offered = [("mine".to_owned(), true), ("shared".to_owned(), false), ("feed".to_owned(), true)];
        let had = vec!["mine-off".to_owned(), "feed".to_owned(), "gone".to_owned()];
        assert_eq!(conflict_ids(&offered, &had), ["mine", "feed", "mine-off", "gone"], "checked ones, then those not offered kept, none twice");
        assert_eq!(conflict_ids(&[("feed".to_owned(), false)], &["feed".to_owned()]), Vec::<String>::new(), "an offered one switched off is dropped");
    }

    /// A weekly time made in this week reads back as the same day and quarters, in summer time and in winter.
    #[test]
    fn a_weekly_time_reads_back_as_it_was_set() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a zone");
        for first in [date(2027, 1, 4), date(2027, 7, 5)] {
            for set in [(Weekday::Monday, 36, 68), (Weekday::Sunday, 0, 95), (Weekday::Wednesday, 53, 54), (Weekday::Friday, 64, QUARTERS)] {
                let range = weekly_range(&zone, first, Weekday::Monday, set).expect("a range");
                assert_eq!(weekly_of(&zone, range), Some(set), "{first} {set:?}");
            }
        }
        let sunday_first = weekly_range(&zone, date(2027, 1, 3), Weekday::Sunday, (Weekday::Monday, 36, 40)).expect("a range");
        let monday = date(2027, 1, 4).at(9, 0, 0, 0).to_zoned(zone.clone()).expect("a time").timestamp().as_second();
        assert_eq!(sunday_first.0, monday, "a week from Sunday has its Monday the day after");
    }

    #[test]
    fn the_week_runs_from_its_first_day() {
        assert_eq!(weekdays(Weekday::Sunday)[..2], [Weekday::Sunday, Weekday::Monday]);
        assert_eq!(weekdays(Weekday::Monday).len(), 7);
        assert_eq!(week_first(Weekday::Monday, date(2027, 1, 6)), date(2027, 1, 4));
        assert_eq!(week_first(Weekday::Sunday, date(2027, 1, 3)), date(2027, 1, 3));
    }

    #[test]
    fn a_quarter_is_said_as_the_clock_says_it_and_the_days_end_is_words() {
        assert_eq!(quarter_words(0, &clock), "00:00");
        assert_eq!(quarter_words(37, &clock), "09:15");
        assert_eq!(quarter_words(95, &clock), "23:45");
        assert_eq!(quarter_words(96, &clock), "End of Day");
    }

    #[test]
    fn the_section_names_its_account_and_shows_where_a_page_may_be_made() {
        assert_eq!(heading(None), "Booking Pages");
        assert_eq!(heading(Some("Work")), "Booking Pages · Work");
        assert!(shows(&[], &MayMake::Yes));
        assert!(!shows(&[], &MayMake::Upgrade));
        assert!(!shows(&[], &MayMake::LimitReached));
        let accounts = [("b".to_owned(), MayMake::Yes), ("a".to_owned(), MayMake::Yes), ("c".to_owned(), MayMake::Upgrade)];
        assert_eq!(account_for_new(Some("b"), &accounts), Some("b"), "the account of the calendar chosen last");
        assert_eq!(account_for_new(Some("c"), &accounts), Some("a"), "else the first that may");
        assert_eq!(account_for_new(None, &accounts[2..]), None);
    }

    /// A new page offers the web calendar's first times, saves what the dialog holds, and a page of single dates keeps
    /// its dates as they are.
    #[test]
    fn a_new_page_starts_with_the_working_week_and_saves_what_it_holds() {
        let mut form = Form::new("u1", list(), None, "Europe/Copenhagen", Weekday::Monday).expect("a form");
        assert_eq!(form.weekly_times().len(), 5);
        assert_eq!(form.weekly_times()[0], Weekly { day: Weekday::Monday, from: 36, to: 68 });
        let today = date(2027, 1, 6);
        assert_eq!(form.problem().as_deref(), Some("Add a title"));
        assert!(form.set("title", " Intro call "));
        assert!(form.set("meet", "false"));
        assert_eq!(form.problem().as_deref(), Some("Add a location"));
        assert!(form.set("location", "Room 4"));
        assert!(form.set("length", "60") && form.set("notice", "forty-eight-hours") && form.set("conflict:shared", "true"));
        assert!(!form.set("length", "7"), "not a length the page offers");
        assert!(!form.set("conflict:days", "true"), "not offered: holidays");
        assert!(!form.set("calendar", "shared"), "not one of the person's own");
        form.remove_time(0);
        form.set_time(0, "6", "40", "96");
        form.add_time();
        assert_eq!(form.problem(), None);
        let fields = form.fields(today);
        assert_eq!((fields.title.as_str(), fields.length, fields.minimum_notice, fields.calendar_id.as_str()), ("Intro call", 60, MinimumNotice::FortyEightHours, "mine"));
        assert_eq!(fields.conflict_calendars, ["shared"]);
        assert_eq!(fields.ranges.len(), 5, "four of the week's, the one moved to Sunday, and the one added");
        assert_eq!(weekly_of(&TimeZone::get("Europe/Copenhagen").expect("a zone"), fields.ranges[0]), Some((Weekday::Sunday, 40, QUARTERS)), "the first set from the second row of the week");
    }

    #[test]
    fn the_sheet_has_its_fields_in_order_and_hides_the_place_while_a_meet_link_is_made() {
        let names = DateNames::default();
        let mut form = Form::new("u1", list(), None, "Europe/Copenhagen", Weekday::Monday).expect("a form");
        let keys = |sheet: &CalendarSheet| sheet.fields.iter().filter(|field| field.kind != "section").map(|field| field.key.clone()).collect::<Vec<_>>();
        let sheet = form.sheet(3, &names, &clock);
        assert_eq!((sheet.title.as_str(), sheet.action.as_str(), sheet.session), ("New Booking Page", "Create", 3));
        assert_eq!(keys(&sheet), ["title", "description", "meet", "calendar", "length", "notice", "times", "conflict:mine", "conflict:shared", "conflict:feed"], "a new page has no Delete");
        form.set("meet", "false");
        assert!(keys(&form.sheet(3, &names, &clock)).contains(&"location".to_owned()));
        let times = form.sheet(3, &names, &clock).fields.into_iter().find(|field| field.kind == "times").and_then(|field| field.times).expect("times");
        assert_eq!((times.days.len(), times.starts.len(), times.ends.len(), times.rows.len()), (7, 96, 97, 5));
        assert_eq!(times.ends[96].words, "End of Day");
        assert_eq!(times.rows[0].said, "Monday, 09:00 to 17:00");
    }

    /// The sidebar lists pages under a heading that names the account where several are open, a free plan's account not
    /// at all, and a page whose signatures do not hold says so.
    #[test]
    fn the_sidebar_lists_the_pages_of_the_accounts_that_have_or_may_make_one() {
        let page = |id: &str, title: &str, verified: bool| BookingPage {
            id: id.into(),
            booking_uid: String::new(),
            calendar_id: "mine".into(),
            title: title.into(),
            description: String::new(),
            location: String::new(),
            with_meet_link: true,
            link: format!("https://calendar.proton.me/bookings#{id}"),
            minimum_notice: MinimumNotice::Off,
            conflict_calendars: Vec::new(),
            verified,
        };
        let accounts = vec![
            AccountPages { user_id: "a".into(), label: "Work".into(), pages: vec![page("p1", "Intro call", true), page("p2", "", false)], may: MayMake::Yes, calendars: list() },
            AccountPages { user_id: "b".into(), label: "Home".into(), pages: Vec::new(), may: MayMake::Upgrade, calendars: list() },
            AccountPages { user_id: "c".into(), label: "Lab".into(), pages: Vec::new(), may: MayMake::Yes, calendars: list() },
        ];
        let rows = rows(&accounts, true);
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["bookings:a", "booking:a/p1", "booking:a/p2", "bookings:c"], "a free plan's account has no section");
        assert_eq!(rows[0].name, "Booking Pages · Work");
        assert_eq!(rows[0].menu[0].act, "new-booking-page");
        assert_eq!(rows[1].spoken, "Intro call, booking page, in mine");
        assert_eq!(rows[1].colour.as_deref(), Some("#273EB2"));
        assert_eq!((rows[2].name.as_str(), rows[2].mark.as_deref()), ("Booking page", Some("unverified")));
        assert!(rows[2].spoken.ends_with("Its signatures could not be verified"));
        assert_eq!(rows[1].menu.iter().map(|act| act.act.as_str()).collect::<Vec<_>>(), ["copy-booking-link", "edit-booking-page", "delete-booking-page"]);
        let alone = super::rows(&accounts[..1], false);
        assert_eq!(alone[0].name, "Booking Pages");
    }

    #[test]
    fn an_account_with_no_calendar_of_its_own_makes_no_page() {
        let shared = vec![calendar("shared", CalendarKind::Shared, true, false)];
        assert_eq!(Form::new("u1", shared, None, "UTC", Weekday::Monday).err(), Some(NEEDS_CALENDAR));
    }
}
