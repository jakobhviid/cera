//! Preferences, an account's page, Mail Rules (DESIGN.md, "Settings and Preferences", Accounts): the account's
//! Auto-Reply and Filters at Proton, its Folders and Labels (`folders.rs`) and its Blocked Senders (`blocked.rs`),
//! each a page over the account's. What each reads and writes is the core's (`cera_core::settings`,
//! `cera_core::filters`), with the requests Proton's web app makes for the same step.
//!
//! Auto-Reply is the web app's form: Duration (fixed, daily, weekly, monthly, permanent) with its dates, days and
//! times, Time Zone and Message, Save; the switch shows the form, and turning it off saves at once. A free plan is
//! refused in the web app's words. Filters lists the account's in Proton's order with a switch each, and Edit…, Move
//! Up, Move Down, Apply to Existing Mail… and Delete… in each row's menu; Add Filter… opens the web app's builder
//! (conditions and actions), Add Sieve Filter… a page to write Sieve in, which Proton checks before it is kept.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::filters::sieve::{Actions, Comparator, Condition, Field, Operator, Simple};
use cera_core::filters::{self, APPLY_WARNING, DEFAULT_FOLDERS, Filter, FilterRefusal, PLAN_LIMIT, SIEVE_TEMPLATE, Target};
use cera_core::mail::MailError;
use cera_core::settings::{AUTO_REPLY_PAID, AUTO_REPLY_PLANS, AutoReply, Repeat, Schedule};
use cera_core::signatures::{plain_text, to_html};
use gtk::{gio, glib};
use jiff::civil;

use super::Host;
use crate::tasks;

/// Where the account's rules pages open: over its page in `dialog`.
#[derive(Clone)]
pub(super) struct Rules {
    pub dialog: adw::PreferencesDialog,
    pub mail: Host,
    pub open: Arc<OpenAccount>,
}

impl Rules {
    fn toast(&self, message: &str) {
        self.dialog.add_toast(adw::Toast::new(message));
    }
}

/// The account's Mail Rules: Auto-Reply, Filters, Folders and Labels, Blocked Senders, each opening its page.
pub(super) fn group(rules: &Rules) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Mail Rules")
        .description("Kept in your Proton account, the same on every device.")
        .build();
    let row = |title: &str, subtitle: &str| {
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).activatable(true).build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        group.add(&row);
        row
    };
    let reply = row("Auto-Reply", "Answers mail while you are away");
    let here = rules.clone();
    reply.connect_activated(move |row| auto_reply_page(&here, row));
    // What the account's notice already knows, without asking.
    let (shown, held) = (reply.downgrade(), Arc::clone(&rules.open));
    tasks::run(async move { held.auto_reply_kept().await }, move |kept| {
        if let (Some(row), Some(kept)) = (shown.upgrade(), kept) {
            row.set_subtitle(if kept.enabled { "On" } else { "Off" });
        }
    });
    let here = rules.clone();
    row("Filters", "Sort mail as it arrives").connect_activated(move |_| filters_page(&here));
    let here = rules.clone();
    row("Folders and Labels", "Names, colours and where each folder sits").connect_activated(move |_| super::folders::page(&here));
    let here = rules.clone();
    row("Blocked Senders", "Addresses whose mail Proton deletes").connect_activated(move |_| blocked_page(&here));
    group
}

/// The account's Blocked Senders, pushed over its page (Go To's Blocked Senders opens it too).
pub(super) fn blocked_page(rules: &Rules) {
    let page = adw::PreferencesPage::new();
    page.add(&super::blocked::group_for(&rules.mail, &rules.open, None));
    push(&rules.dialog, "Blocked Senders", &page, None);
}

/// Pushes a page titled `title` over the account's, with `end` at the end of its header bar.
pub(super) fn push(dialog: &adw::PreferencesDialog, title: &str, content: &impl IsA<gtk::Widget>, end: Option<&gtk::Button>) -> adw::NavigationPage {
    let (page, _, header) = shell(dialog, title, content);
    if let Some(end) = end {
        header.pack_end(end);
    }
    page
}

/// A page pushed over the account's: its toolbar view (to put the content in later) and its header bar.
fn shell(dialog: &adw::PreferencesDialog, title: &str, content: &impl IsA<gtk::Widget>) -> (adw::NavigationPage, adw::ToolbarView, adw::HeaderBar) {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(content));
    let page = adw::NavigationPage::builder().title(glib::markup_escape_text(title)).child(&toolbar).build();
    dialog.push_subpage(&page);
    (page, toolbar, header)
}

/// A header bar's Save.
pub(super) fn save_button() -> gtk::Button {
    gtk::Button::builder().label("Save").css_classes(["suggested-action"]).build()
}

/// A page that says it is reading, pushed at once so the row answers the click.
fn reading(dialog: &adw::PreferencesDialog, title: &str) -> (adw::ToolbarView, adw::HeaderBar) {
    let spinner = adw::Spinner::builder().width_request(32).height_request(32).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    let (_, toolbar, header) = shell(dialog, title, &spinner);
    (toolbar, header)
}

/// A paragraph of dimmed words in a group.
fn words(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).wrap(true).xalign(0.0).css_classes(["dimmed"]).build()
}

/// A text area in a card, for a message or Sieve.
fn text_area(text: &str, label: &str, monospace: bool) -> (gtk::ScrolledWindow, gtk::TextView) {
    let view = gtk::TextView::builder()
        .wrap_mode(if monospace { gtk::WrapMode::None } else { gtk::WrapMode::WordChar })
        .monospace(monospace)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(8)
        .right_margin(8)
        .accepts_tab(monospace)
        .build();
    view.buffer().set_text(text);
    view.update_property(&[gtk::accessible::Property::Label(label)]);
    let scroller = gtk::ScrolledWindow::builder().child(&view).min_content_height(if monospace { 320 } else { 160 }).css_classes(["card"]).build();
    (scroller, view)
}

fn text_of(view: &gtk::TextView) -> String {
    let buffer = view.buffer();
    buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).to_string()
}

fn strings(words: &[&str]) -> gtk::StringList {
    gtk::StringList::new(words)
}

// Auto-Reply.

/// The days of the week as the form lists them, Monday first, with JavaScript's numbers (Sunday 0).
const WEEKDAYS: [(u8, &str, &str); 7] = [
    (1, "Monday", "Mon"),
    (2, "Tuesday", "Tue"),
    (3, "Wednesday", "Wed"),
    (4, "Thursday", "Thu"),
    (5, "Friday", "Fri"),
    (6, "Saturday", "Sat"),
    (0, "Sunday", "Sun"),
];

/// The web app's line under Duration for each kind (`getDurationDescription`).
fn repeat_meaning(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Fixed => "Auto-reply is active from the start time to the end time.",
        Repeat::Daily => "Auto-reply is always active on the days of the week you select, between the selected hours.",
        Repeat::Weekly => "Auto-reply is active each week between the selected start and end time.",
        Repeat::Monthly => "Auto-reply is active each month between the selected start and end time.",
        Repeat::Permanent => "Auto-reply is active until you turn it off.",
    }
}

/// A time of day as two spin buttons, hours and minutes, each shown with two digits.
struct TimeRow {
    row: adw::ActionRow,
    hour: gtk::SpinButton,
    minute: gtk::SpinButton,
}

impl TimeRow {
    fn new(title: &str, time: civil::Time) -> Self {
        let spin = |top: f64, value: i8, label: &str| {
            let button = gtk::SpinButton::with_range(0.0, top, 1.0);
            button.set_value(f64::from(value));
            button.set_valign(gtk::Align::Center);
            button.set_wrap(true);
            button.set_numeric(true);
            button.update_property(&[gtk::accessible::Property::Label(label)]);
            button.connect_output(|button| {
                button.set_text(&format!("{:02}", button.value() as i64));
                glib::Propagation::Stop
            });
            button
        };
        let row = adw::ActionRow::builder().title(title).build();
        let hour = spin(23.0, time.hour(), &format!("{title}, hours"));
        let minute = spin(59.0, time.minute(), &format!("{title}, minutes"));
        let both = gtk::Box::builder().spacing(4).valign(gtk::Align::Center).build();
        both.append(&hour);
        both.append(&gtk::Label::new(Some(":")));
        both.append(&minute);
        row.add_suffix(&both);
        Self { row, hour, minute }
    }

    fn time(&self) -> civil::Time {
        civil::Time::new(self.hour.value() as i8, self.minute.value() as i8, 0, 0).unwrap_or_default()
    }
}

/// A date chosen on a calendar that drops from the row.
struct DateRow {
    row: adw::ActionRow,
    calendar: gtk::Calendar,
}

impl DateRow {
    fn new(title: &str, date: civil::Date) -> Self {
        let row = adw::ActionRow::builder().title(title).build();
        let calendar = gtk::Calendar::new();
        if let Ok(shown) = glib::DateTime::from_local(i32::from(date.year()), i32::from(date.month()), i32::from(date.day()), 12, 0, 0.0) {
            calendar.select_day(&shown);
        }
        let label = gtk::Label::new(Some(&shown_date(date)));
        let popover = gtk::Popover::builder().child(&calendar).build();
        let button = gtk::MenuButton::builder().child(&label).popover(&popover).valign(gtk::Align::Center).build();
        button.update_property(&[gtk::accessible::Property::Label(title)]);
        let (shown, closed) = (label.clone(), popover.clone());
        calendar.connect_day_selected(move |calendar| {
            shown.set_text(&shown_date(date_of(calendar)));
            closed.popdown();
        });
        row.add_suffix(&button);
        row.set_activatable_widget(Some(&button));
        Self { row, calendar }
    }

    fn date(&self) -> civil::Date {
        date_of(&self.calendar)
    }
}

fn date_of(calendar: &gtk::Calendar) -> civil::Date {
    let chosen = calendar.date();
    civil::Date::new(chosen.year() as i16, chosen.month() as i8, chosen.day_of_month() as i8).unwrap_or_default()
}

fn shown_date(date: civil::Date) -> String {
    date.strftime("%-d %B %Y").to_string()
}

/// A day of the week or of the month, chosen from a list.
fn day_row(title: &str, monthly: bool, day: u8) -> adw::ComboRow {
    if monthly {
        let days: Vec<String> = (1..=31).map(|day| day.to_string()).collect();
        let model = gtk::StringList::new(&days.iter().map(String::as_str).collect::<Vec<_>>());
        adw::ComboRow::builder().title(title).model(&model).selected(u32::from(day.min(30))).build()
    } else {
        let names: Vec<&str> = WEEKDAYS.iter().map(|(_, name, _)| *name).collect();
        let at = WEEKDAYS.iter().position(|(value, _, _)| *value == day).unwrap_or(0);
        adw::ComboRow::builder().title(title).model(&strings(&names)).selected(at as u32).build()
    }
}

fn weekday_of(row: &adw::ComboRow) -> u8 {
    WEEKDAYS.get(row.selected() as usize).map_or(1, |(value, _, _)| *value)
}

/// The form's fields, all made once and shown for the duration chosen.
struct ReplyForm {
    duration: adw::ComboRow,
    days: adw::ActionRow,
    day_toggles: Vec<(u8, gtk::ToggleButton)>,
    start_date: DateRow,
    start_weekday: adw::ComboRow,
    start_monthday: adw::ComboRow,
    start_time: TimeRow,
    end_date: DateRow,
    end_weekday: adw::ComboRow,
    end_monthday: adw::ComboRow,
    end_time: TimeRow,
    zone: adw::ComboRow,
    zones: Vec<String>,
    message: gtk::TextView,
    /// The message as Proton has it, when it holds more than lines (sent as it is unless the text is changed).
    rich: Option<String>,
}

impl ReplyForm {
    fn repeat(&self) -> Repeat {
        Repeat::ALL.get(self.duration.selected() as usize).copied().unwrap_or(Repeat::Fixed)
    }

    /// Shows the rows the duration chosen has.
    fn show(&self) {
        let repeat = self.repeat();
        self.duration.set_subtitle(repeat_meaning(repeat));
        let fixed = repeat == Repeat::Fixed;
        self.days.set_visible(repeat == Repeat::Daily);
        self.start_date.row.set_visible(fixed);
        self.end_date.row.set_visible(fixed);
        self.start_weekday.set_visible(repeat == Repeat::Weekly);
        self.end_weekday.set_visible(repeat == Repeat::Weekly);
        self.start_monthday.set_visible(repeat == Repeat::Monthly);
        self.end_monthday.set_visible(repeat == Repeat::Monthly);
        let timed = repeat != Repeat::Permanent;
        self.start_time.row.set_visible(timed);
        self.end_time.row.set_visible(timed);
        self.zone.set_visible(timed);
    }

    fn schedule(&self) -> Schedule {
        let (start, end) = (self.start_time.time(), self.end_time.time());
        match self.repeat() {
            Repeat::Permanent => Schedule::Permanent,
            Repeat::Fixed => Schedule::Fixed { start: self.start_date.date().to_datetime(start), end: self.end_date.date().to_datetime(end) },
            Repeat::Daily => Schedule::Daily {
                days: self.day_toggles.iter().filter(|(_, toggle)| toggle.is_active()).map(|(day, _)| *day).collect(),
                start,
                end,
            },
            Repeat::Weekly => Schedule::Weekly { start_day: weekday_of(&self.start_weekday), start, end_day: weekday_of(&self.end_weekday), end },
            Repeat::Monthly => Schedule::Monthly {
                start_day: self.start_monthday.selected() as u8,
                start,
                end_day: self.end_monthday.selected() as u8,
                end,
            },
        }
    }

    /// The auto-reply the form says, on, from `kept`.
    fn reply(&self, kept: &AutoReply) -> AutoReply {
        let zone = self.zones.get(self.zone.selected() as usize).cloned().unwrap_or_else(|| kept.zone.clone());
        let zoned = AutoReply { zone, ..kept.clone() };
        let mut reply = zoned.with_schedule(&self.schedule());
        let text = text_of(&self.message);
        reply.message = match &self.rich {
            Some(html) if plain_text(html).is_none() && text == html_as_text(html) => html.clone(),
            _ => to_html(&text),
        };
        reply.enabled = true;
        reply
    }
}

/// A message with more than lines in it, shown as its text for reading.
fn html_as_text(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for character in html.replace("<br>", "\n").replace("</div>", "\n").replace("</p>", "\n").chars() {
        match character {
            '<' => inside = true,
            '>' => inside = false,
            other if !inside => out.push(other),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").trim_end().to_owned()
}

/// The form for `reply` as it starts: Proton's when it is on or has a schedule to come, else the web app's new one
/// (fixed, from now to a week on), keeping the message.
fn form_reply(kept: &AutoReply) -> AutoReply {
    let now = jiff::Timestamp::now();
    let ended = kept.repeat == Repeat::Fixed && kept.end_time <= now.as_second();
    if (!kept.enabled && ended) || kept.zone.is_empty() {
        let zone = jiff::tz::TimeZone::system().iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned()).unwrap_or_else(|| "UTC".to_owned());
        AutoReply::new_default(Some(kept), &zone, now)
    } else {
        kept.clone()
    }
}

fn auto_reply_page(rules: &Rules, row: &adw::ActionRow) {
    let (toolbar, header) = reading(&rules.dialog, "Auto-Reply");
    let held = Arc::clone(&rules.open);
    let (rules, row) = (rules.clone(), row.downgrade());
    tasks::run(
        async move {
            let paid = held.paid_mail().await;
            (held.auto_reply().await, paid)
        },
        move |(read, paid)| match read {
            Ok(kept) => {
                let paid = paid.unwrap_or(false);
                if let Some(row) = row.upgrade() {
                    row.set_subtitle(if kept.enabled { "On" } else { "Off" });
                }
                toolbar.set_content(Some(&auto_reply_form(&rules, &header, kept, paid, row)));
            }
            Err(problem) => {
                rules.toast(&format!("The auto-reply could not be read: {problem}"));
                rules.dialog.pop_subpage();
            }
        },
    );
}

fn auto_reply_form(rules: &Rules, header: &adw::HeaderBar, kept: AutoReply, paid: bool, summary: glib::WeakRef<adw::ActionRow>) -> adw::PreferencesPage {
    let content = adw::PreferencesPage::new();
    let top = adw::PreferencesGroup::builder()
        .description("Set automatic replies to inform senders you are out of the office or unable to respond.")
        .build();
    let switch = adw::SwitchRow::builder().title("Auto-Reply").active(kept.enabled).build();
    top.add(&switch);
    if !paid {
        top.add(&adw::ActionRow::builder().title("A paid feature").subtitle(AUTO_REPLY_PLANS).build());
    }
    content.add(&top);

    let start = form_reply(&kept);
    let schedule = start.schedule();
    let (fixed_start, fixed_end) = match &schedule {
        Schedule::Fixed { start, end } => (*start, *end),
        _ => {
            let now = jiff::Zoned::now().datetime();
            (now, now)
        }
    };
    let (time_start, time_end) = match &schedule {
        Schedule::Daily { start, end, .. } | Schedule::Weekly { start, end, .. } | Schedule::Monthly { start, end, .. } => (*start, *end),
        Schedule::Fixed { start, end } => (start.time(), end.time()),
        Schedule::Permanent => (civil::Time::midnight(), civil::Time::midnight()),
    };
    let (week_start, week_end) = match &schedule {
        Schedule::Weekly { start_day, end_day, .. } => (*start_day, *end_day),
        _ => (1, 5),
    };
    let (month_start, month_end) = match &schedule {
        Schedule::Monthly { start_day, end_day, .. } => (*start_day, *end_day),
        _ => (0, 0),
    };
    let chosen_days: Vec<u8> = match &schedule {
        Schedule::Daily { days, .. } => days.clone(),
        _ => vec![1, 2, 3, 4, 5],
    };

    let when = adw::PreferencesGroup::builder().title("Schedule").build();
    let durations: Vec<&str> = Repeat::ALL.iter().map(|repeat| repeat.words()).collect();
    let duration = adw::ComboRow::builder()
        .title("Duration")
        .model(&strings(&durations))
        .selected(Repeat::ALL.iter().position(|repeat| *repeat == start.repeat).unwrap_or(0) as u32)
        .build();
    let days = adw::ActionRow::builder().title("Days of the Week").build();
    let toggles_box = gtk::Box::builder().spacing(2).valign(gtk::Align::Center).css_classes(["linked"]).build();
    let day_toggles: Vec<(u8, gtk::ToggleButton)> = WEEKDAYS
        .iter()
        .map(|(value, name, short)| {
            let toggle = gtk::ToggleButton::builder().label(*short).active(chosen_days.contains(value)).tooltip_text(*name).build();
            toggle.update_property(&[gtk::accessible::Property::Label(name)]);
            toggles_box.append(&toggle);
            (*value, toggle)
        })
        .collect();
    days.add_suffix(&toggles_box);
    let zones = cera_calendar::zones::offered();
    let zone_at = zones.iter().position(|zone| *zone == start.zone).unwrap_or(0);
    let zone = adw::ComboRow::builder()
        .title("Time Zone")
        .model(&gtk::StringList::new(&zones.iter().map(String::as_str).collect::<Vec<_>>()))
        .selected(zone_at as u32)
        .enable_search(true)
        .build();
    zone.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), None::<&gtk::Expression>, "string")));
    let rich = plain_text(&start.message).is_none().then(|| start.message.clone());
    let shown_message = plain_text(&start.message).unwrap_or_else(|| html_as_text(&start.message));
    let (scroller, message) = text_area(&shown_message, "Message (auto-reply)", false);
    let form = Rc::new(ReplyForm {
        duration,
        days,
        day_toggles,
        start_date: DateRow::new("Start Date", fixed_start.date()),
        start_weekday: day_row("Start Weekday", false, week_start),
        start_monthday: day_row("Start Day of Month", true, month_start),
        start_time: TimeRow::new("Start Time", time_start),
        end_date: DateRow::new("End Date", fixed_end.date()),
        end_weekday: day_row("End Weekday", false, week_end),
        end_monthday: day_row("End Day of Month", true, month_end),
        end_time: TimeRow::new("End Time", time_end),
        zone,
        zones,
        message,
        rich,
    });
    when.add(&form.duration);
    when.add(&form.days);
    when.add(&form.start_date.row);
    when.add(&form.start_weekday);
    when.add(&form.start_monthday);
    when.add(&form.start_time.row);
    when.add(&form.end_date.row);
    when.add(&form.end_weekday);
    when.add(&form.end_monthday);
    when.add(&form.end_time.row);
    when.add(&form.zone);
    form.show();
    let shown = Rc::clone(&form);
    form.duration.connect_selected_notify(move |_| shown.show());
    content.add(&when);

    let written = adw::PreferencesGroup::builder().title("Message").build();
    let message_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).build();
    message_box.append(&scroller);
    if form.rich.is_some() {
        message_box.append(&words("This message has formatting written on Proton’s page. Saved unchanged, it keeps it; changed here, it becomes plain lines."));
    } else {
        message_box.append(&words("Plain lines. Pictures are not sent in an auto-reply."));
    }
    written.add(&message_box);
    content.add(&written);

    let save = save_button();
    header.pack_end(&save);
    let kept = Rc::new(RefCell::new(kept));
    let showing = move |on: bool, when: &adw::PreferencesGroup, written: &adw::PreferencesGroup, save: &gtk::Button| {
        when.set_visible(on && paid);
        written.set_visible(on && paid);
        save.set_visible(on && paid);
    };
    showing(switch.is_active(), &when, &written, &save);

    let quiet = Rc::new(Cell::new(false));
    let (here, kept_for, quiet_for, when_for, written_for, save_for, summary_for) =
        (rules.clone(), Rc::clone(&kept), Rc::clone(&quiet), when.clone(), written.clone(), save.clone(), summary.clone());
    switch.connect_active_notify(move |switch| {
        if quiet_for.get() {
            return;
        }
        let on = switch.is_active();
        if on && !paid {
            // The web app's refusal, in its words; the switch stays off.
            here.toast(AUTO_REPLY_PAID);
            quiet_for.set(true);
            switch.set_active(false);
            quiet_for.set(false);
            return;
        }
        if on || !kept_for.borrow().enabled {
            showing(on, &when_for, &written_for, &save_for);
            return;
        }
        // Turning off an auto-reply that is on saves at once; the switch moves back if Proton refuses.
        let off = AutoReply { enabled: false, ..kept_for.borrow().clone() };
        let (held, here, kept, quiet, switch, when, written, save, summary) = (
            Arc::clone(&here.open),
            here.clone(),
            Rc::clone(&kept_for),
            Rc::clone(&quiet_for),
            switch.clone(),
            when_for.clone(),
            written_for.clone(),
            save_for.clone(),
            summary_for.clone(),
        );
        switch.set_sensitive(false);
        tasks::run(async move { held.set_auto_reply(&off).await }, move |result| {
            switch.set_sensitive(true);
            match result {
                Ok(saved) => {
                    *kept.borrow_mut() = saved;
                    showing(false, &when, &written, &save);
                    if let Some(row) = summary.upgrade() {
                        row.set_subtitle("Off");
                    }
                    here.toast("Auto-reply disabled");
                }
                Err(problem) => {
                    quiet.set(true);
                    switch.set_active(true);
                    quiet.set(false);
                    here.toast(&format!("The auto-reply could not be turned off: {problem}"));
                }
            }
        });
    });

    let here = rules.clone();
    save.connect_clicked(move |button| {
        let reply = form.reply(&kept.borrow());
        if let Schedule::Fixed { start, end } = reply.schedule()
            && end <= start
        {
            here.toast("The end must come after the start");
            return;
        }
        if reply.repeat == Repeat::Daily && reply.days_selected.is_empty() {
            here.toast("Choose at least one day of the week");
            return;
        }
        button.set_sensitive(false);
        let (held, here, kept, button, summary) = (Arc::clone(&here.open), here.clone(), Rc::clone(&kept), button.clone(), summary.clone());
        tasks::run(async move { held.set_auto_reply(&reply).await }, move |result| {
            button.set_sensitive(true);
            match result {
                Ok(saved) => {
                    *kept.borrow_mut() = saved;
                    if let Some(row) = summary.upgrade() {
                        row.set_subtitle("On");
                    }
                    here.toast("Auto-reply updated");
                }
                Err(problem) => here.toast(&format!("The auto-reply could not be saved: {problem}")),
            }
        });
    });
    content
}

// Filters.

/// What the Filters page holds: the list as Proton has it, the plan, the account's folders and labels, and the rows
/// shown.
struct FiltersPage {
    rules: Rules,
    filters: RefCell<Vec<Filter>>,
    paid: bool,
    folders: Vec<Target>,
    labels: Vec<Target>,
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<gtk::Widget>>,
    add: adw::ButtonRow,
    add_sieve: adw::ButtonRow,
}

fn filters_page(rules: &Rules) {
    let (toolbar, _) = reading(&rules.dialog, "Filters");
    let held = Arc::clone(&rules.open);
    let rules = rules.clone();
    tasks::run(
        async move {
            let paid = held.paid_mail().await.unwrap_or(false);
            let places = held.places().await;
            (held.filters().await, paid, places)
        },
        move |(read, paid, places)| {
            let filters = match read {
                Ok(filters) => filters,
                Err(problem) => {
                    rules.toast(&format!("The filters could not be read: {problem}"));
                    rules.dialog.pop_subpage();
                    return;
                }
            };
            let (folders, labels) = places.as_ref().map(filters::targets).unwrap_or_default();
            let content = adw::PreferencesPage::new();
            let group = adw::PreferencesGroup::builder()
                .description("Proton sorts mail as it arrives, in this order, before it reaches any mailbox.")
                .build();
            content.add(&group);
            let adding = adw::PreferencesGroup::new();
            let add = adw::ButtonRow::builder().title("Add Filter…").start_icon_name("list-add-symbolic").build();
            let add_sieve = adw::ButtonRow::builder().title("Add Sieve Filter…").start_icon_name("list-add-symbolic").build();
            adding.add(&add);
            adding.add(&add_sieve);
            content.add(&adding);
            let page = Rc::new(FiltersPage {
                rules,
                filters: RefCell::new(filters),
                paid,
                folders,
                labels,
                group,
                rows: RefCell::new(Vec::new()),
                add: add.clone(),
                add_sieve: add_sieve.clone(),
            });
            let here = Rc::clone(&page);
            add.connect_activated(move |_| simple_editor(&here, None));
            let here = Rc::clone(&page);
            add_sieve.connect_activated(move |_| sieve_editor(&here, None));
            fill(&page);
            toolbar.set_content(Some(&content));
        },
    );
}

/// Puts a row in the list for each filter, in Proton's order, and says the plan's limit when it is reached.
fn fill(page: &Rc<FiltersPage>) {
    for row in page.rows.borrow_mut().drain(..) {
        page.group.remove(&row);
    }
    let filters = page.filters.borrow().clone();
    let room = filters::may_turn_on(&filters, page.paid);
    // A new filter is on, so a free plan with one on already makes none until it is turned off (`hasReachedFiltersLimit`).
    page.add.set_sensitive(room);
    page.add_sieve.set_sensitive(room);
    let mut rows = Vec::new();
    if filters.is_empty() {
        let none = adw::ActionRow::builder().title("No filters").css_classes(["dim-label"]).build();
        rows.push(none.upcast());
    }
    for (at, filter) in filters.iter().enumerate() {
        rows.push(filter_row(page, filter, at, filters.len()).upcast());
    }
    if !room {
        rows.push(adw::ActionRow::builder().title("Get more filters").subtitle(PLAN_LIMIT).build().upcast());
    }
    for row in &rows {
        page.group.add(row);
    }
    *page.rows.borrow_mut() = rows;
}

fn filter_row(page: &Rc<FiltersPage>, filter: &Filter, at: usize, count: usize) -> adw::ActionRow {
    let subtitle = match &filter.simple {
        Some(simple) => filters::describe(simple, &page.folders, &page.labels),
        None => "Written in Sieve".to_owned(),
    };
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(&filter.name))
        .subtitle(glib::markup_escape_text(&subtitle))
        .subtitle_lines(2)
        .activatable(true)
        .build();
    let switch = gtk::Switch::builder().active(filter.enabled).valign(gtk::Align::Center).build();
    switch.update_property(&[gtk::accessible::Property::Label(&format!("{} on", filter.name))]);
    let (here, id) = (Rc::clone(page), filter.id.clone());
    switch.connect_state_set(move |switch, on| {
        switch.set_sensitive(false);
        let (held, here, id, switch) = (Arc::clone(&here.rules.open), Rc::clone(&here), id.clone(), switch.clone());
        tasks::run(async move { held.set_filter_enabled(&id, on).await }, move |result| {
            switch.set_sensitive(true);
            match result {
                Ok(changed) => replace(&here, changed),
                Err(problem) => here.rules.toast(&refused(&problem, "The filter could not be changed")),
            }
            fill(&here);
        });
        glib::Propagation::Stop
    });
    row.add_suffix(&switch);

    let actions = gio::SimpleActionGroup::new();
    let act = |name: &str, enabled: bool, then: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.set_enabled(enabled);
        action.connect_activate(move |_, _| then());
        actions.add_action(&action);
    };
    let (here, edited) = (Rc::clone(page), filter.clone());
    act("edit", true, Box::new(move || edit(&here, &edited)));
    let here = Rc::clone(page);
    act("up", at > 0, Box::new(move || reorder(&here, at, at - 1)));
    let here = Rc::clone(page);
    act("down", at + 1 < count, Box::new(move || reorder(&here, at, at + 1)));
    let (here, id) = (Rc::clone(page), filter.id.clone());
    act("apply", true, Box::new(move || apply(&here, &id)));
    let (here, gone) = (Rc::clone(page), filter.clone());
    act("delete", true, Box::new(move || delete(&here, &gone)));
    row.insert_action_group("filter", Some(&actions));
    let menu = gio::Menu::new();
    let first = gio::Menu::new();
    first.append(Some(if filter.simple.is_some() { "Edit…" } else { "Edit Sieve…" }), Some("filter.edit"));
    first.append(Some("Move Up"), Some("filter.up"));
    first.append(Some("Move Down"), Some("filter.down"));
    menu.append_section(None, &first);
    let second = gio::Menu::new();
    second.append(Some("Apply to Existing Mail…"), Some("filter.apply"));
    second.append(Some("Delete…"), Some("filter.delete"));
    menu.append_section(None, &second);
    let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).valign(gtk::Align::Center).css_classes(["flat"]).build();
    button.update_property(&[gtk::accessible::Property::Label(&format!("{}, more", filter.name))]);
    row.add_suffix(&button);
    let (here, edited) = (Rc::clone(page), filter.clone());
    row.connect_activated(move |_| edit(&here, &edited));
    row
}

/// The words for a refusal: the web app's own for the builder's and the plan's, else what went wrong.
fn refused(problem: &MailError, what: &str) -> String {
    match problem {
        MailError::Filter(refusal) => refusal.to_string(),
        other => format!("{what}: {other}"),
    }
}

/// Keeps Proton's answer for a filter in the page's list.
fn replace(page: &FiltersPage, changed: Filter) {
    let mut filters = page.filters.borrow_mut();
    match filters.iter_mut().find(|filter| filter.id == changed.id) {
        Some(filter) => *filter = changed,
        None => filters.push(changed),
    }
}

fn edit(page: &Rc<FiltersPage>, filter: &Filter) {
    if filter.simple.is_some() { simple_editor(page, Some(filter)) } else { sieve_editor(page, Some(filter)) }
}

fn reorder(page: &Rc<FiltersPage>, from: usize, to: usize) {
    let mut ids: Vec<String> = page.filters.borrow().iter().map(|filter| filter.id.clone()).collect();
    if from >= ids.len() || to >= ids.len() {
        return;
    }
    ids.swap(from, to);
    let (held, here) = (Arc::clone(&page.rules.open), Rc::clone(page));
    tasks::run(async move { held.order_filters(&ids).await }, move |result| match result {
        Ok(ordered) => {
            *here.filters.borrow_mut() = ordered;
            fill(&here);
        }
        Err(problem) => here.rules.toast(&refused(&problem, "The filters could not be ordered")),
    });
}

fn apply(page: &Rc<FiltersPage>, id: &str) {
    let dialog = adw::AlertDialog::new(Some("Apply Filter to Existing Mail?"), Some(APPLY_WARNING));
    dialog.add_responses(&[("cancel", "_Cancel"), ("apply", "_Apply")]);
    dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("cancel");
    let (here, id) = (Rc::clone(page), id.to_owned());
    dialog.connect_response(Some("apply"), move |_, _| {
        let (held, here, id) = (Arc::clone(&here.rules.open), Rc::clone(&here), id.clone());
        tasks::run(async move { held.apply_filter(&id).await }, move |result| match result {
            Ok(()) => here.rules.toast("Proton is applying the filter to your mail"),
            Err(problem) => here.rules.toast(&refused(&problem, "The filter could not be applied")),
        });
    });
    dialog.present(Some(&page.rules.dialog));
}

fn delete(page: &Rc<FiltersPage>, filter: &Filter) {
    let dialog = adw::AlertDialog::new(Some("Delete filter?"), Some("Are you sure you want to delete this filter?"));
    dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (here, id, name) = (Rc::clone(page), filter.id.clone(), filter.name.clone());
    dialog.connect_response(Some("delete"), move |_, _| {
        let (held, here, id, name) = (Arc::clone(&here.rules.open), Rc::clone(&here), id.clone(), name.clone());
        let gone = id.clone();
        tasks::run(async move { held.delete_filter(&id).await }, move |result| match result {
            Ok(()) => {
                here.filters.borrow_mut().retain(|filter| filter.id != gone);
                fill(&here);
                here.rules.toast(&format!("{name} deleted"));
            }
            Err(problem) => here.rules.toast(&refused(&problem, "The filter could not be deleted")),
        });
    });
    dialog.present(Some(&page.rules.dialog));
}

/// One condition as the builder edits it.
struct ConditionRows {
    group: adw::PreferencesGroup,
    field: adw::ComboRow,
    comparator: adw::ComboRow,
    attachment: adw::ComboRow,
    values: RefCell<Vec<adw::EntryRow>>,
    add_value: adw::ButtonRow,
}

impl ConditionRows {
    fn condition(&self) -> Condition {
        let field = Field::ALL.get(self.field.selected() as usize).copied().unwrap_or(Field::Subject);
        if field == Field::Attachments {
            let comparator = if self.attachment.selected() == 1 { Comparator::DoesNotContain } else { Comparator::Contains };
            return Condition { field, comparator, values: Vec::new() };
        }
        let comparator = Comparator::ALL.get(self.comparator.selected() as usize).copied().unwrap_or(Comparator::Contains);
        let values = self.values.borrow().iter().map(|row| row.text().trim().to_owned()).filter(|value| !value.is_empty()).collect();
        Condition { field, comparator, values }
    }

    fn show(&self) {
        let attachments = Field::ALL.get(self.field.selected() as usize) == Some(&Field::Attachments);
        self.comparator.set_visible(!attachments);
        self.attachment.set_visible(attachments);
        self.add_value.set_visible(!attachments);
        for row in self.values.borrow().iter() {
            row.set_visible(!attachments);
        }
    }

    fn add_value(self: &Rc<Self>, value: &str) {
        let row = adw::EntryRow::builder().title("Value").text(value).build();
        let remove = gtk::Button::builder().icon_name("list-remove-symbolic").valign(gtk::Align::Center).css_classes(["flat"]).tooltip_text("Remove Value").build();
        let (this, shown) = (Rc::downgrade(self), row.downgrade());
        remove.connect_clicked(move |_| {
            if let (Some(this), Some(row)) = (this.upgrade(), shown.upgrade()) {
                this.values.borrow_mut().retain(|kept| kept != &row);
                this.group.remove(&row);
            }
        });
        row.add_suffix(&remove);
        // Each value is a row of its own, before Add Value.
        self.group.remove(&self.add_value);
        self.group.add(&row);
        self.group.add(&self.add_value);
        self.values.borrow_mut().push(row);
    }
}

/// The builder: Name, the conditions, the actions; Save checks them as the web app does and sends the filter.
fn simple_editor(page: &Rc<FiltersPage>, filter: Option<&Filter>) {
    let start = filter.and_then(|filter| filter.simple.clone()).unwrap_or(Simple {
        operator: Operator::All,
        conditions: vec![Condition { field: Field::Subject, comparator: Comparator::Contains, values: Vec::new() }],
        actions: Actions::default(),
    });
    let content = adw::PreferencesPage::new();
    let naming = adw::PreferencesGroup::new();
    let name = adw::EntryRow::builder().title("Name").text(filter.map(|filter| filter.name.as_str()).unwrap_or_default()).build();
    naming.add(&name);
    let operators = [Operator::All, Operator::Any];
    let operator = adw::ComboRow::builder()
        .title("Apply When")
        .model(&strings(&operators.iter().map(|operator| operator.words()).collect::<Vec<_>>()))
        .selected(u32::from(start.operator == Operator::Any))
        .build();
    naming.add(&operator);
    content.add(&naming);

    // The conditions, each a group, before the group that adds one.
    let conditions: Rc<RefCell<Vec<Rc<ConditionRows>>>> = Rc::new(RefCell::new(Vec::new()));
    let adding = adw::PreferencesGroup::new();
    let add_condition = adw::ButtonRow::builder().title("Add Condition").start_icon_name("list-add-symbolic").build();
    adding.add(&add_condition);
    let titles = {
        let (conditions, operator) = (Rc::clone(&conditions), operator.clone());
        Rc::new(move || {
            let joined = if operator.selected() == 1 { "Or" } else { "And" };
            for (at, condition) in conditions.borrow().iter().enumerate() {
                condition.group.set_title(if at == 0 { "If" } else { joined });
            }
        })
    };
    let titled = Rc::clone(&titles);
    operator.connect_selected_notify(move |_| titled());
    let make = {
        let (content, conditions, adding, titles) = (content.clone(), Rc::clone(&conditions), adding.clone(), Rc::clone(&titles));
        Rc::new(move |condition: &Condition| {
            let group = adw::PreferencesGroup::new();
            let field = adw::ComboRow::builder()
                .title("Field")
                .model(&strings(&Field::ALL.iter().map(|field| field.words()).collect::<Vec<_>>()))
                .selected(Field::ALL.iter().position(|field| *field == condition.field).unwrap_or(0) as u32)
                .build();
            let comparator = adw::ComboRow::builder()
                .title("Match")
                .model(&strings(&Comparator::ALL.iter().map(|comparator| comparator.words()).collect::<Vec<_>>()))
                .selected(Comparator::ALL.iter().position(|comparator| *comparator == condition.comparator).unwrap_or(0) as u32)
                .build();
            let attachment = adw::ComboRow::builder()
                .title("Attachment")
                .model(&strings(&["With attachment", "Without attachment"]))
                .selected(u32::from(condition.field == Field::Attachments && condition.comparator == Comparator::DoesNotContain))
                .build();
            let add_value = adw::ButtonRow::builder().title("Add Value").start_icon_name("list-add-symbolic").build();
            let remove = gtk::Button::builder().icon_name("user-trash-symbolic").css_classes(["flat"]).tooltip_text("Remove Condition").build();
            group.set_header_suffix(Some(&remove));
            group.add(&field);
            group.add(&comparator);
            group.add(&attachment);
            group.add(&add_value);
            let rows = Rc::new(ConditionRows { group: group.clone(), field, comparator, attachment, values: RefCell::new(Vec::new()), add_value });
            for value in &condition.values {
                rows.add_value(value);
            }
            if condition.values.is_empty() {
                rows.add_value("");
            }
            rows.show();
            let shown = Rc::downgrade(&rows);
            rows.field.connect_selected_notify(move |_| {
                if let Some(rows) = shown.upgrade() {
                    rows.show();
                }
            });
            let more = Rc::downgrade(&rows);
            rows.add_value.connect_activated(move |_| {
                if let Some(rows) = more.upgrade() {
                    rows.add_value("");
                }
            });
            let (gone, content_for, conditions_for, titles_for) = (Rc::downgrade(&rows), content.clone(), Rc::clone(&conditions), Rc::clone(&titles));
            remove.connect_clicked(move |_| {
                let Some(rows) = gone.upgrade() else { return };
                conditions_for.borrow_mut().retain(|kept| !Rc::ptr_eq(kept, &rows));
                content_for.remove(&rows.group);
                titles_for();
            });
            content.remove(&adding);
            content.add(&group);
            content.add(&adding);
            conditions.borrow_mut().push(rows);
            titles();
        })
    };
    for condition in &start.conditions {
        make(condition);
    }
    content.add(&adding);
    let made = Rc::clone(&make);
    add_condition.connect_activated(move |_| made(&Condition { field: Field::Subject, comparator: Comparator::Contains, values: Vec::new() }));

    // The actions.
    let actions = adw::PreferencesGroup::builder().title("Then").build();
    let (folder_now, labels_now) = filters::split_places(&start.actions.file_into, &page.folders, &page.labels);
    let mut folder_values: Vec<Option<String>> = vec![None];
    let mut folder_words: Vec<String> = vec!["Do Not Move".to_owned()];
    for (value, words) in DEFAULT_FOLDERS {
        folder_values.push(Some(value.to_owned()));
        folder_words.push(words.to_owned());
    }
    for target in &page.folders {
        folder_values.push(Some(target.path.clone()));
        folder_words.push(format!("{}{}", " ∙ ".repeat(target.level), target.name));
    }
    let move_to = adw::ComboRow::builder()
        .title("Move To")
        .model(&gtk::StringList::new(&folder_words.iter().map(String::as_str).collect::<Vec<_>>()))
        .selected(folder_values.iter().position(|value| *value == folder_now).unwrap_or(0) as u32)
        .build();
    actions.add(&move_to);
    let label_rows: Vec<(String, adw::SwitchRow)> = page
        .labels
        .iter()
        .map(|target| (target.path.clone(), adw::SwitchRow::builder().title(glib::markup_escape_text(&target.name)).active(labels_now.contains(&target.path)).build()))
        .collect();
    if !label_rows.is_empty() {
        let label_as = adw::ExpanderRow::builder().title("Label As").subtitle(labels_now.join(", ")).build();
        for (_, row) in &label_rows {
            label_as.add_row(row);
        }
        actions.add(&label_as);
    }
    let mark_read = adw::SwitchRow::builder().title("Mark as Read").active(start.actions.mark_read).build();
    let star = adw::SwitchRow::builder().title("Star").active(start.actions.star).build();
    actions.add(&mark_read);
    actions.add(&star);
    let reply_on = start.actions.auto_reply.as_deref().is_some_and(|reply| !reply.is_empty());
    let send_reply = adw::SwitchRow::builder().title("Send Auto-Reply").active(reply_on).build();
    if !page.paid {
        send_reply.set_sensitive(reply_on);
        send_reply.set_subtitle("This feature is only available for paid users");
    }
    actions.add(&send_reply);
    content.add(&actions);
    let replying = adw::PreferencesGroup::builder().title("Auto-Reply").build();
    let reply_text = start.actions.auto_reply.as_deref().map(|html| plain_text(html).unwrap_or_else(|| html_as_text(html))).unwrap_or_default();
    let (scroller, reply_view) = text_area(&reply_text, "Auto-reply message", false);
    replying.add(&scroller);
    replying.set_visible(reply_on);
    content.add(&replying);
    let shown = replying.clone();
    send_reply.connect_active_notify(move |row| shown.set_visible(row.is_active()));

    let save = save_button();
    let title = if filter.is_some() { "Edit Filter" } else { "New Filter" };
    push(&page.rules.dialog, title, &content, Some(&save));
    let (here, id) = (Rc::clone(page), filter.map(|filter| filter.id.clone()));
    save.connect_clicked(move |button| {
        let folder = folder_values.get(move_to.selected() as usize).cloned().flatten();
        let labels: Vec<String> = label_rows.iter().filter(|(_, row)| row.is_active()).map(|(path, _)| path.clone()).collect();
        let simple = Simple {
            operator: if operator.selected() == 1 { Operator::Any } else { Operator::All },
            conditions: conditions.borrow().iter().map(|rows| rows.condition()).collect(),
            actions: Actions {
                file_into: filters::join_places(folder.as_deref(), &labels),
                mark_read: mark_read.is_active(),
                star: star.is_active(),
                auto_reply: send_reply.is_active().then(|| to_html(&text_of(&reply_view))),
            },
        };
        let name = name.text().trim().to_owned();
        let problem = filters::name_problem(&here.filters.borrow(), &name, id.as_deref()).or_else(|| filters::simple_problem(&simple));
        if let Some(problem) = problem {
            here.rules.toast(&problem.to_string());
            return;
        }
        button.set_sensitive(false);
        let (held, here, id, button) = (Arc::clone(&here.rules.open), Rc::clone(&here), id.clone(), button.clone());
        tasks::run(
            async move {
                match id {
                    Some(id) => held.update_filter(&id, &name, &simple).await,
                    None => held.create_filter(&name, &simple).await,
                }
            },
            move |result| {
                button.set_sensitive(true);
                match result {
                    Ok(saved) => {
                        replace(&here, saved);
                        fill(&here);
                        here.rules.dialog.pop_subpage();
                        here.rules.toast("Filter saved");
                    }
                    Err(problem) => here.rules.toast(&refused(&problem, "The filter could not be saved")),
                }
            },
        );
    });
}

/// A Sieve filter: Name and the script, which Proton checks before keeping it; where Proton finds a problem, the page
/// says on which line.
fn sieve_editor(page: &Rc<FiltersPage>, filter: Option<&Filter>) {
    let content = adw::PreferencesPage::new();
    let naming = adw::PreferencesGroup::new();
    let name = adw::EntryRow::builder().title("Name").text(filter.map(|filter| filter.name.as_str()).unwrap_or_default()).build();
    naming.add(&name);
    content.add(&naming);
    let written = adw::PreferencesGroup::builder()
        .title("Sieve")
        .description("Proton checks the script when it is saved.")
        .build();
    let (scroller, view) = text_area(filter.map_or(SIEVE_TEMPLATE, |filter| filter.sieve.as_str()), "Sieve script", true);
    let issues = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["error"]).visible(false).margin_top(8).build();
    let both = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    both.append(&scroller);
    both.append(&issues);
    written.add(&both);
    content.add(&written);
    let save = save_button();
    let title = if filter.is_some() { "Edit Sieve Filter" } else { "New Sieve Filter" };
    push(&page.rules.dialog, title, &content, Some(&save));
    let (here, id) = (Rc::clone(page), filter.map(|filter| filter.id.clone()));
    save.connect_clicked(move |button| {
        let name = name.text().trim().to_owned();
        if let Some(problem) = filters::name_problem(&here.filters.borrow(), &name, id.as_deref()) {
            here.rules.toast(&problem.to_string());
            return;
        }
        let script = text_of(&view);
        button.set_sensitive(false);
        issues.set_visible(false);
        let (held, here, id, button, issues) = (Arc::clone(&here.rules.open), Rc::clone(&here), id.clone(), button.clone(), issues.clone());
        tasks::run(
            async move {
                match id {
                    Some(id) => held.update_sieve_filter(&id, &name, &script).await,
                    None => held.create_sieve_filter(&name, &script).await,
                }
            },
            move |result| {
                button.set_sensitive(true);
                match result {
                    Ok(saved) => {
                        replace(&here, saved);
                        fill(&here);
                        here.rules.dialog.pop_subpage();
                        here.rules.toast("Filter saved");
                    }
                    Err(MailError::Filter(FilterRefusal::Sieve(found))) => {
                        let lines: Vec<String> = found.iter().map(ToString::to_string).collect();
                        issues.set_text(&lines.join("\n"));
                        issues.set_visible(true);
                    }
                    Err(problem) => here.rules.toast(&refused(&problem, "The filter could not be saved")),
                }
            },
        );
    });
}
