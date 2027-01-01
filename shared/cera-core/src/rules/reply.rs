//! The Auto-Reply form (DESIGN.md, "Settings and Preferences", Accounts, Mail Rules; the web app's `AutoReplyForm`):
//! the switch, and while it is on the schedule (a duration and what each kind of duration asks for), the time zone and
//! the message. The duration's words, the days of the week, which fields a duration shows, the form as it starts, and
//! what Save refuses are here; GNOME's Preferences and the Mac's Settings draw the same. Read with the account's plan
//! and the auto-reply at Proton (`OpenAccount::auto_reply`, `paid_mail`); Save is one request
//! (`OpenAccount::set_auto_reply`).

use cera_wire::messages::Value;
use cera_wire::views::SettingsRow;
use jiff::civil;

use super::{Rows, choice_of, choices, number_of, on_of, text_of};
use crate::settings::{AUTO_REPLY_LONGEST, AUTO_REPLY_PAID, AUTO_REPLY_PLANS, AUTO_REPLY_TOO_LONG, AutoReply, Repeat, Schedule};
use crate::signatures::{plain_text, to_html};

pub const TITLE: &str = "Auto-Reply";
pub const ABOUT: &str = "Set automatic replies to inform senders you are out of the office or unable to respond.";
pub const A_PAID_FEATURE: &str = "A paid feature";
pub const SCHEDULE: &str = "Schedule";
pub const MESSAGE: &str = "Message";
pub const SAVE: &str = "Save";
pub const SAVED: &str = "Auto-reply updated";
pub const DISABLED: &str = "Auto-reply disabled";
pub const END_BEFORE_START: &str = "The end must come after the start";
pub const NO_DAY: &str = "Choose at least one day of the week";
pub const PAID_REFUSAL: &str = AUTO_REPLY_PAID;
pub const PLAIN_LINES: &str = "Plain lines. Pictures are not sent in an auto-reply.";
pub const FORMATTED: &str =
    "This message has formatting written on Proton’s page. Saved unchanged, it keeps it; changed here, it becomes plain lines.";

pub fn not_saved_words(problem: &str) -> String {
    format!("The auto-reply could not be saved: {problem}")
}

pub fn not_turned_off_words(problem: &str) -> String {
    format!("The auto-reply could not be turned off: {problem}")
}

pub fn not_read_words(problem: &str) -> String {
    format!("The auto-reply could not be read: {problem}")
}

/// The days of the week as the form lists them, Monday first, with JavaScript's numbers (Sunday 0), their names and
/// their short names.
pub const WEEKDAYS: [(u8, &str, &str); 7] = [
    (1, "Monday", "Mon"),
    (2, "Tuesday", "Tue"),
    (3, "Wednesday", "Wed"),
    (4, "Thursday", "Thu"),
    (5, "Friday", "Fri"),
    (6, "Saturday", "Sat"),
    (0, "Sunday", "Sun"),
];

/// The web app's line under Duration for each kind (`getDurationDescription`).
pub fn repeat_meaning(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Fixed => "Auto-reply is active from the start time to the end time.",
        Repeat::Daily => "Auto-reply is always active on the days of the week you select, between the selected hours.",
        Repeat::Weekly => "Auto-reply is active each week between the selected start and end time.",
        Repeat::Monthly => "Auto-reply is active each month between the selected start and end time.",
        Repeat::Permanent => "Auto-reply is active until you turn it off.",
    }
}

fn repeat_key(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Fixed => "fixed",
        Repeat::Daily => "daily",
        Repeat::Weekly => "weekly",
        Repeat::Monthly => "monthly",
        Repeat::Permanent => "permanent",
    }
}

/// A message with more than lines in it, shown as its text for reading.
pub fn html_as_text(html: &str) -> String {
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

/// The auto-reply as the form starts: Proton's when it is on or has a schedule to come, else the web app's new one
/// (fixed, from now to a week on), keeping the message. `zone` is this computer's, as Proton keeps it.
pub fn form_reply(kept: &AutoReply, zone: &str, now: jiff::Timestamp) -> AutoReply {
    let ended = kept.repeat == Repeat::Fixed && kept.end_time <= now.as_second();
    if (!kept.enabled && ended) || kept.zone.is_empty() { AutoReply::new_default(Some(kept), zone, now) } else { kept.clone() }
}

/// The form: what it shows and what the person changed.
pub struct Reply {
    /// As Proton has it, for the switch's turning off and the fields a change leaves alone.
    pub kept: AutoReply,
    pub paid: bool,
    pub on: bool,
    repeat: Repeat,
    days: Vec<u8>,
    start_date: civil::Date,
    end_date: civil::Date,
    start_time: civil::Time,
    end_time: civil::Time,
    start_weekday: u8,
    end_weekday: u8,
    start_monthday: u8,
    end_monthday: u8,
    zone: String,
    message: String,
    /// The message as Proton has it, when it holds more than lines (sent as it is unless the text is changed).
    rich: Option<String>,
}

impl Reply {
    /// The form for `kept`, on a plan that is `paid` or not; `zone` this computer's, `now` the time it opens.
    pub fn new(kept: AutoReply, paid: bool, zone: &str, now: jiff::Timestamp) -> Self {
        let start = form_reply(&kept, zone, now);
        let schedule = start.schedule();
        let today = now.to_zoned(jiff::tz::TimeZone::get(&start.zone).unwrap_or(jiff::tz::TimeZone::UTC)).datetime();
        let (start_date, end_date) = match &schedule {
            Schedule::Fixed { start, end } => (start.date(), end.date()),
            _ => (today.date(), today.date()),
        };
        let (start_time, end_time) = match &schedule {
            Schedule::Daily { start, end, .. } | Schedule::Weekly { start, end, .. } | Schedule::Monthly { start, end, .. } => (*start, *end),
            Schedule::Fixed { start, end } => (start.time(), end.time()),
            Schedule::Permanent => (civil::Time::midnight(), civil::Time::midnight()),
        };
        let (start_weekday, end_weekday) = match &schedule {
            Schedule::Weekly { start_day, end_day, .. } => (*start_day, *end_day),
            _ => (1, 5),
        };
        let (start_monthday, end_monthday) = match &schedule {
            Schedule::Monthly { start_day, end_day, .. } => (*start_day, *end_day),
            _ => (0, 0),
        };
        let days = match &schedule {
            Schedule::Daily { days, .. } => days.clone(),
            _ => vec![1, 2, 3, 4, 5],
        };
        let rich = plain_text(&start.message).is_none().then(|| start.message.clone());
        let message = plain_text(&start.message).unwrap_or_else(|| html_as_text(&start.message));
        Self {
            on: kept.enabled,
            paid,
            repeat: start.repeat,
            days,
            start_date,
            end_date,
            start_time,
            end_time,
            start_weekday,
            end_weekday,
            start_monthday: start_monthday.min(30),
            end_monthday: end_monthday.min(30),
            zone: start.zone,
            message,
            rich,
            kept,
        }
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    fn schedule(&self) -> Schedule {
        let (start, end) = (self.start_time, self.end_time);
        match self.repeat {
            Repeat::Permanent => Schedule::Permanent,
            Repeat::Fixed => Schedule::Fixed { start: self.start_date.to_datetime(start), end: self.end_date.to_datetime(end) },
            Repeat::Daily => Schedule::Daily { days: WEEKDAYS.iter().map(|(day, ..)| *day).filter(|day| self.days.contains(day)).collect(), start, end },
            Repeat::Weekly => Schedule::Weekly { start_day: self.start_weekday, start, end_day: self.end_weekday, end },
            Repeat::Monthly => Schedule::Monthly { start_day: self.start_monthday, start, end_day: self.end_monthday, end },
        }
    }

    /// What Save sends: the auto-reply the form says, on, or why not (the web app's checks: its words, and the
    /// plan's).
    pub fn reply(&self) -> Result<AutoReply, String> {
        if !self.paid {
            return Err(PAID_REFUSAL.to_owned());
        }
        let zoned = AutoReply { zone: if self.zone.is_empty() { self.kept.zone.clone() } else { self.zone.clone() }, ..self.kept.clone() };
        let mut reply = zoned.with_schedule(&self.schedule());
        reply.message = match &self.rich {
            Some(html) if plain_text(html).is_none() && self.message == html_as_text(html) => html.clone(),
            _ => to_html(&self.message),
        };
        reply.enabled = true;
        if let Schedule::Fixed { start, end } = reply.schedule()
            && end <= start
        {
            return Err(END_BEFORE_START.to_owned());
        }
        if reply.repeat == Repeat::Daily && reply.days_selected.is_empty() {
            return Err(NO_DAY.to_owned());
        }
        if reply.message.chars().count() > AUTO_REPLY_LONGEST {
            return Err(AUTO_REPLY_TOO_LONG.to_owned());
        }
        Ok(reply)
    }

    /// The auto-reply as it is after turning it off (saved at once when it was on).
    pub fn off(&self) -> AutoReply {
        AutoReply { enabled: false, ..self.kept.clone() }
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.group(TITLE);
        rows.switch("on", TITLE, ABOUT, self.on);
        if !self.paid {
            rows.note("paid", A_PAID_FEATURE, AUTO_REPLY_PLANS);
        }
        if !(self.on && self.paid) {
            return rows.finish();
        }
        rows.group(SCHEDULE);
        let durations = Repeat::ALL.iter().map(|repeat| (repeat_key(*repeat), repeat.words())).collect::<Vec<_>>();
        rows.choice("repeat", "Duration", repeat_meaning(self.repeat), choices(durations), repeat_key(self.repeat));
        let fixed = self.repeat == Repeat::Fixed;
        if self.repeat == Repeat::Daily {
            for (day, name, _) in WEEKDAYS {
                rows.switch(&format!("day/{day}"), name, "", self.days.contains(&day));
            }
        }
        if fixed {
            rows.date("start-date", "Start Date", &self.start_date.to_string());
        }
        if self.repeat == Repeat::Weekly {
            rows.choice("start-weekday", "Start Weekday", "", weekday_choices(), &self.start_weekday.to_string());
        }
        if self.repeat == Repeat::Monthly {
            rows.choice("start-monthday", "Start Day of Month", "", monthday_choices(), &self.start_monthday.to_string());
        }
        if self.repeat != Repeat::Permanent {
            rows.time("start-time", "Start Time", self.start_time);
        }
        if fixed {
            rows.date("end-date", "End Date", &self.end_date.to_string());
        }
        if self.repeat == Repeat::Weekly {
            rows.choice("end-weekday", "End Weekday", "", weekday_choices(), &self.end_weekday.to_string());
        }
        if self.repeat == Repeat::Monthly {
            rows.choice("end-monthday", "End Day of Month", "", monthday_choices(), &self.end_monthday.to_string());
        }
        if self.repeat != Repeat::Permanent {
            rows.time("end-time", "End Time", self.end_time);
            let zone = if self.zone.is_empty() { self.kept.zone.as_str() } else { self.zone.as_str() };
            let zone = if zone.is_empty() { "UTC" } else { zone };
            rows.row(
                "zone",
                "Time Zone",
                "",
                cera_wire::views::Control::Zone { zone: zone.to_owned(), words: crate::zone_picker::label(zone, jiff::Timestamp::now()), change: "Change…".to_owned() },
            );
        }
        rows.group(MESSAGE);
        rows.area("message", "Message (auto-reply)", "", &self.message, false);
        rows.said("message-about", if self.rich.is_some() { FORMATTED } else { PLAIN_LINES });
        rows.save(SAVE);
        rows.finish()
    }

    /// A control's change.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        let weekday = |value: &Value| choice_of(value)?.parse::<u8>().ok().filter(|day| *day < 7).ok_or_else(|| "Cera has no such day.".to_owned());
        let monthday = |value: &Value| choice_of(value)?.parse::<u8>().ok().filter(|day| *day < 31).ok_or_else(|| "Cera has no such day.".to_owned());
        let time_of = |was: civil::Time, key: &str, value: &Value| -> Result<civil::Time, String> {
            // "start-time/hours" and "start-time/minutes" are the two steppers of a time.
            let number = number_of(value)?;
            let (hour, minute) = if key.ends_with("hours") { (number, i64::from(was.minute())) } else { (i64::from(was.hour()), number) };
            let hour = i8::try_from(hour).ok().filter(|hour| (0..24).contains(hour)).ok_or("An hour from 0 to 23.")?;
            let minute = i8::try_from(minute).ok().filter(|minute| (0..60).contains(minute)).ok_or("A minute from 0 to 59.")?;
            civil::Time::new(hour, minute, 0, 0).map_err(|_| "That is not a time.".to_owned())
        };
        let date_of = |value: &Value| -> Result<civil::Date, String> { text_of(value)?.parse().map_err(|_| "That is not a day.".to_owned()) };
        match key {
            "on" => self.on = on_of(value)?,
            "repeat" => {
                let chosen = choice_of(value)?;
                self.repeat = Repeat::ALL.iter().copied().find(|repeat| repeat_key(*repeat) == chosen).ok_or_else(|| format!("Cera has no duration {chosen}."))?;
            }
            "start-date" => self.start_date = date_of(value)?,
            "end-date" => self.end_date = date_of(value)?,
            "start-weekday" => self.start_weekday = weekday(value)?,
            "end-weekday" => self.end_weekday = weekday(value)?,
            "start-monthday" => self.start_monthday = monthday(value)?,
            "end-monthday" => self.end_monthday = monthday(value)?,
            "zone" => self.zone = cera_calendar::zones::proton_zone(choice_of(value)?).to_owned(),
            "message" => self.message = text_of(value)?.to_owned(),
            other if other.starts_with("start-time/") => self.start_time = time_of(self.start_time, other, value)?,
            other if other.starts_with("end-time/") => self.end_time = time_of(self.end_time, other, value)?,
            other => {
                let day = other.strip_prefix("day/").and_then(|day| day.parse::<u8>().ok()).filter(|day| WEEKDAYS.iter().any(|(each, ..)| each == day));
                let Some(day) = day else { return Err("That is not a control of this form.".to_owned()) };
                if on_of(value)? {
                    if !self.days.contains(&day) {
                        self.days.push(day);
                    }
                } else {
                    self.days.retain(|chosen| *chosen != day);
                }
            }
        }
        Ok(())
    }
}

fn weekday_choices() -> Vec<cera_wire::views::Choice> {
    WEEKDAYS.iter().map(|(day, name, _)| cera_wire::views::Choice { key: day.to_string(), title: (*name).to_owned() }).collect()
}

fn monthday_choices() -> Vec<cera_wire::views::Choice> {
    (0..31).map(|day| cera_wire::views::Choice { key: day.to_string(), title: (day + 1).to_string() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_wire::views::Control;

    fn now() -> jiff::Timestamp {
        "2027-01-05T10:00:00Z".parse().expect("a time")
    }

    fn off() -> AutoReply {
        AutoReply { enabled: false, message: String::new(), subject: "Auto".to_owned(), repeat: Repeat::Fixed, days_selected: Vec::new(), start_time: 0, end_time: 0, zone: String::new() }
    }

    fn titles(rows: &[SettingsRow]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).filter(|title| !title.is_empty()).collect()
    }

    #[test]
    fn a_new_auto_reply_starts_as_the_web_apps_does_and_each_duration_asks_for_its_own_fields() {
        let mut form = Reply::new(off(), true, "Europe/Copenhagen", now());
        assert!(!form.on);
        assert_eq!(titles(&form.rows(1)), ["Auto-Reply"], "off, only the switch shows");
        form.set("on", &Value::Switch(true)).expect("on");
        assert_eq!(form.repeat(), Repeat::Fixed, "from now to a week on");
        let fixed = form.rows(1);
        assert_eq!(titles(&fixed), ["Auto-Reply", "Duration", "Start Date", "Start Time", "End Date", "End Time", "Time Zone", "Message (auto-reply)"]);
        let message = fixed.iter().find(|row| row.title == "Message (auto-reply)").expect("the message");
        assert!(matches!(&message.slots[0].control, Control::Area { value, .. } if value == crate::settings::AUTO_REPLY_DEFAULT), "the web app's message");
        for (duration, expected) in [
            ("daily", vec!["Auto-Reply", "Duration", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday", "Start Time", "End Time", "Time Zone"]),
            ("weekly", vec!["Auto-Reply", "Duration", "Start Weekday", "Start Time", "End Weekday", "End Time", "Time Zone"]),
            ("monthly", vec!["Auto-Reply", "Duration", "Start Day of Month", "Start Time", "End Day of Month", "End Time", "Time Zone"]),
            ("permanent", vec!["Auto-Reply", "Duration"]),
        ] {
            form.set("repeat", &Value::Choice(duration.to_owned())).expect("a duration");
            let shown = form.rows(1);
            let mut kept = titles(&shown);
            kept.retain(|title| *title != "Message (auto-reply)");
            assert_eq!(kept, expected, "{duration}");
            let duration_row = shown.iter().find(|row| row.title == "Duration").expect("Duration");
            assert_eq!(duration_row.meaning, repeat_meaning(form.repeat()));
        }
        assert!(form.set("repeat", &Value::Choice("sometimes".to_owned())).is_err());
    }

    #[test]
    fn the_plan_decides_whether_the_form_opens_and_a_free_plan_is_refused_in_the_web_apps_words() {
        let mut free = Reply::new(off(), false, "UTC", now());
        free.set("on", &Value::Switch(true)).expect("kept");
        let shown = free.rows(1);
        assert_eq!(titles(&shown), ["Auto-Reply", "A paid feature"], "nothing to set on a free plan");
        assert_eq!(free.reply(), Err(AUTO_REPLY_PAID.to_owned()));
    }

    #[test]
    fn save_is_checked_as_the_web_app_checks_it() {
        let mut form = Reply::new(off(), true, "UTC", now());
        form.set("on", &Value::Switch(true)).expect("on");
        let saved = form.reply().expect("the starting form may be saved");
        assert!(saved.enabled);
        assert_eq!(saved.message, crate::settings::AUTO_REPLY_DEFAULT);
        assert_eq!(saved.end_time - saved.start_time, 7 * 86_400 + 2 * 3600);
        // The end before the start.
        form.set("end-date", &Value::Text("2027-01-01".to_owned())).expect("a day");
        assert_eq!(form.reply(), Err(END_BEFORE_START.to_owned()));
        // Daily with no day.
        form.set("repeat", &Value::Choice("daily".to_owned())).expect("daily");
        for day in 1..=5 {
            form.set(&format!("day/{day}"), &Value::Switch(false)).expect("a day off");
        }
        assert_eq!(form.reply(), Err(NO_DAY.to_owned()));
        form.set("day/0", &Value::Switch(true)).expect("Sunday");
        form.set("day/1", &Value::Switch(true)).expect("Monday");
        assert_eq!(form.reply().expect("daily on two days").days_selected, [1, 0], "Monday first, as the form lists them");
        // Too long a message.
        form.set("message", &Value::Text("x".repeat(AUTO_REPLY_LONGEST + 1))).expect("text");
        assert_eq!(form.reply(), Err(AUTO_REPLY_TOO_LONG.to_owned()));
    }

    #[test]
    fn a_time_is_two_steppers_and_a_message_with_formatting_is_sent_unchanged_unless_it_is_edited() {
        let mut kept = off();
        kept.enabled = true;
        kept.zone = "Europe/Copenhagen".to_owned();
        kept.repeat = Repeat::Daily;
        kept.days_selected = vec![1];
        kept.start_time = 9 * 3600;
        kept.end_time = 17 * 3600 + 30 * 60;
        kept.message = "<p>Away <b>today</b></p>".to_owned();
        let mut form = Reply::new(kept.clone(), true, "UTC", now());
        let rows = form.rows(4);
        let end = rows.iter().find(|row| row.title == "End Time").expect("End Time");
        let values: Vec<i64> = end.slots.iter().map(|slot| match &slot.control { Control::Stepper { value, .. } => *value, other => panic!("{other:?}") }).collect();
        assert_eq!(values, [17, 30]);
        assert!(rows.iter().any(|row| row.meaning == FORMATTED));
        assert_eq!(form.reply().expect("unchanged").message, kept.message, "kept as Proton has it");
        form.set("end-time/hours", &Value::Number(18)).expect("an hour");
        assert_eq!(form.reply().expect("saved").end_time, 18 * 3600 + 30 * 60);
        assert!(form.set("end-time/hours", &Value::Number(24)).is_err());
        form.set("message", &Value::Text("Away".to_owned())).expect("edited");
        assert_eq!(form.reply().expect("saved").message, "Away", "changed here, it becomes plain lines");
    }

    #[test]
    fn turning_it_off_keeps_the_schedule_and_only_the_switch() {
        let mut kept = off();
        kept.enabled = true;
        kept.zone = "UTC".to_owned();
        kept.start_time = now().as_second() - 3600;
        kept.end_time = now().as_second() + 3600;
        let form = Reply::new(kept.clone(), true, "UTC", now());
        assert!(form.on);
        assert_eq!(form.off(), AutoReply { enabled: false, ..kept });
    }
}
