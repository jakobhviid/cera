//! Repeat's choices and its Custom… page as words (DESIGN.md, "The event's pane"): the Repeat line's choices in the web
//! calendar's order (Does Not Repeat, the named rules `Preset::offered_in` gives for the event's day and the week's
//! start, Custom…), and the Custom… page's rows, their choices and which show, made from what is chosen so far, with
//! the rule's summary. GNOME's pane (`linux/cera/src/calendar/repeat.rs`, `popover.rs`) and the Mac's inspector
//! (`remote::calendar_edit`) read the same words. Asks nothing.

use cera_calendar::custom::{Custom, DOES_NOT_REPEAT, Ends, Frequency, LAST_DAY, MonthlyOn, Preset, last_in_month, ordinal, place_in_month, weekday_name};
use cera_calendar::rules::COUNT_MAX;
use cera_wire::calendar::{PaneAct, RepeatChosen, RepeatDay, RepeatPage, SheetChoice};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

/// The page's title.
pub const CUSTOM_REPEAT: &str = "Custom Repeat";
/// The Repeat line's last choice where the rule is none of the named ones.
pub const CUSTOM_CHOICE: &str = "Custom…";
/// The interval's row, and what a screen reader calls its field and the frequency's.
pub const EVERY: &str = "Every";
pub const EVERY_SAID: &str = "Every how many";
pub const UNITS_SAID: &str = "Repeats by";
/// The frequencies, in [`Frequency::ALL`]'s order.
pub const UNITS: [&str; 4] = ["Days", "Weeks", "Months", "Years"];
/// What a screen reader calls the week's days, and says of the day the event starts.
pub const DAYS_SAID: &str = "On these days";
pub const START_DAY_SAID: &str = "The day the event starts, always one";
/// A monthly rule's row.
pub const MONTHLY: &str = "On";
/// How the rule ends, in the choices' order: never, after a count, on a day.
pub const ENDS: &str = "Ends";
pub const ENDS_CHOICES: [&str; 3] = ["Never", "After", "On Date"];
pub const TIMES: &str = "Times";
pub const UNTIL: &str = "On";
/// The page's buttons on the Mac (GNOME's sub-page gives its rule as it is left).
pub const DONE: &str = "Done";
pub const CANCEL: &str = "Cancel";
/// What a change of the repeat says.
pub fn repeat_said(title: &str) -> String {
    format!("Changed the repeat of “{title}”")
}

/// The week as the page shows it, Monday first.
pub const WEEK: [Weekday; 7] = [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday, Weekday::Saturday, Weekday::Sunday];

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// A monthly rule's choices for an event starting on `start`: its day of the month, its weekday's place where it is
/// the first to fourth, and the last weekday where it is the last one.
pub fn monthly_choices(start: Date) -> Vec<(MonthlyOn, String)> {
    let mut choices = vec![(MonthlyOn::Date, format!("On Day {}", start.day()))];
    if place_in_month(start) <= 4 {
        choices.push((MonthlyOn::Weekday, format!("On the {} {}", capitalised(ordinal(place_in_month(start))), weekday_name(start.weekday()))));
    }
    if last_in_month(start) {
        choices.push((MonthlyOn::LastWeekday, format!("On the Last {}", weekday_name(start.weekday()))));
    }
    choices
}

/// A monthly choice shown for a rule: one for "the fifth" is the last, as the page offers it.
pub fn monthly_shown(custom: &Custom, start: Date) -> MonthlyOn {
    if custom.monthly == MonthlyOn::Weekday && place_in_month(start) > 4 { MonthlyOn::LastWeekday } else { custom.monthly }
}

/// The Repeat line's choices for an event starting on `start` whose rule is `rule` (none: it does not repeat), the
/// one it is now `on`: Does Not Repeat (`none`), each named rule (`preset:<n>`), and Custom… (`custom`), which names
/// the rule where it is none of the named ones ("Every 2 weeks on Tuesday…").
pub fn choices(start: Date, week_start: Weekday, rule: Option<&str>, zone: &TimeZone) -> Vec<PaneAct> {
    let custom_now = rule.and_then(|rule| Custom::from_rule(rule, start, zone));
    let presets = Preset::offered_in(start, week_start);
    let preset_now = custom_now.as_ref().and_then(|custom| Preset::of_in(custom, start, week_start));
    let mut acts = vec![PaneAct { act: "none".into(), title: DOES_NOT_REPEAT.into(), on: rule.is_none(), ..PaneAct::default() }];
    for (at, preset) in presets.iter().enumerate() {
        acts.push(PaneAct { act: format!("preset:{at}"), title: preset.title_in(start, week_start), on: preset_now == Some(*preset), ..PaneAct::default() });
    }
    let custom_words = custom_now.as_ref().filter(|_| preset_now.is_none()).map(|custom| custom.words_in(start, week_start));
    acts.push(PaneAct {
        act: "custom".into(),
        title: custom_words.map_or_else(|| CUSTOM_CHOICE.to_owned(), |words| format!("{words}…")),
        on: rule.is_some() && preset_now.is_none(),
        ..PaneAct::default()
    });
    acts
}

/// The rule a Repeat choice makes for an event starting on `start` (`all_day` as it is): none for `none`, a named
/// rule's; None for `custom` (its page) or a choice not offered.
pub fn rule_of_choice(choice: &str, start: Date, week_start: Weekday, all_day: bool, zone: &TimeZone) -> Option<Option<String>> {
    if choice == "none" {
        return Some(None);
    }
    let at: usize = choice.strip_prefix("preset:")?.parse().ok()?;
    let preset = Preset::offered_in(start, week_start).get(at).copied()?;
    Some(Some(preset.custom_in(start, week_start).rule(start, all_day, zone)))
}

fn frequency_name(frequency: Frequency) -> &'static str {
    match frequency {
        Frequency::Daily => "daily",
        Frequency::Weekly => "weekly",
        Frequency::Monthly => "monthly",
        Frequency::Yearly => "yearly",
    }
}

fn day_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "MO",
        Weekday::Tuesday => "TU",
        Weekday::Wednesday => "WE",
        Weekday::Thursday => "TH",
        Weekday::Friday => "FR",
        Weekday::Saturday => "SA",
        Weekday::Sunday => "SU",
    }
}

fn monthly_name(on: MonthlyOn) -> &'static str {
    match on {
        MonthlyOn::Date => "date",
        MonthlyOn::Weekday => "weekday",
        MonthlyOn::LastWeekday => "last-weekday",
    }
}

/// What the page has chosen, as the wire says it.
pub fn chosen_of(custom: &Custom, start: Date) -> RepeatChosen {
    let a_month_on = start.checked_add(jiff::Span::new().months(1)).unwrap_or(start).min(LAST_DAY);
    let (ends, count, until) = match custom.ends {
        Ends::Never => ("never", 10, a_month_on),
        Ends::After(count) => ("after", count, a_month_on),
        Ends::On(day) => ("on", 10, day),
    };
    RepeatChosen {
        frequency: frequency_name(custom.frequency).into(),
        interval: custom.interval.max(1),
        days: WEEK.iter().filter(|day| custom.days.contains(day) || **day == start.weekday()).map(|day| day_name(*day).to_owned()).collect(),
        monthly: monthly_name(monthly_shown(custom, start)).into(),
        ends: ends.into(),
        count,
        until: until.to_string(),
    }
}

/// The rule the wire's choice is for an event starting on `start`, held to what the page allows: the interval within
/// the frequency's most, the start's day always one, a count of 1 to [`COUNT_MAX`], an end day from the start to
/// [`LAST_DAY`] (a month after the start where none reads).
pub fn custom_of(chosen: &RepeatChosen, start: Date) -> Custom {
    let frequency = match chosen.frequency.as_str() {
        "daily" => Frequency::Daily,
        "monthly" => Frequency::Monthly,
        "yearly" => Frequency::Yearly,
        _ => Frequency::Weekly,
    };
    let mut days: Vec<Weekday> = WEEK.iter().filter(|day| chosen.days.iter().any(|name| name == day_name(**day))).copied().collect();
    if !days.contains(&start.weekday()) {
        days.push(start.weekday());
    }
    days.sort_by_key(|day| day.to_monday_zero_offset());
    let offered: Vec<MonthlyOn> = monthly_choices(start).into_iter().map(|(on, _)| on).collect();
    let monthly = match chosen.monthly.as_str() {
        "weekday" => MonthlyOn::Weekday,
        "last-weekday" => MonthlyOn::LastWeekday,
        _ => MonthlyOn::Date,
    };
    let monthly = if offered.contains(&monthly) { monthly } else { MonthlyOn::Date };
    let a_month_on = start.checked_add(jiff::Span::new().months(1)).unwrap_or(start).min(LAST_DAY);
    let ends = match chosen.ends.as_str() {
        "after" => Ends::After(chosen.count.clamp(1, COUNT_MAX)),
        "on" => Ends::On(chosen.until.parse::<Date>().unwrap_or(a_month_on).max(start).min(LAST_DAY)),
        _ => Ends::Never,
    };
    Custom { frequency, interval: chosen.interval.clamp(1, frequency.interval_max()), days, monthly, ends }
}

/// The Custom… page for an event starting on `start`, from what is chosen (`custom`), in a week from `week_start`.
pub fn page(custom: &Custom, start: Date, week_start: Weekday) -> RepeatPage {
    RepeatPage {
        title: CUSTOM_REPEAT.into(),
        every: EVERY.into(),
        interval_max: custom.frequency.interval_max(),
        frequencies: Frequency::ALL.iter().zip(UNITS).map(|(frequency, words)| SheetChoice { value: frequency_name(*frequency).into(), words: words.into() }).collect(),
        days: if custom.frequency == Frequency::Weekly {
            WEEK.iter()
                .map(|day| {
                    let name = weekday_name(*day);
                    let locked = *day == start.weekday();
                    RepeatDay {
                        value: day_name(*day).into(),
                        short: name[..2].to_owned(),
                        name: name.into(),
                        on: locked || custom.days.contains(day),
                        locked,
                        said: if locked { START_DAY_SAID.to_owned() } else { String::new() },
                    }
                })
                .collect()
        } else {
            Vec::new()
        },
        days_said: DAYS_SAID.into(),
        monthly_title: MONTHLY.into(),
        monthly: if custom.frequency == Frequency::Monthly {
            monthly_choices(start).into_iter().map(|(on, words)| SheetChoice { value: monthly_name(on).into(), words }).collect()
        } else {
            Vec::new()
        },
        ends_title: ENDS.into(),
        ends: ["never", "after", "on"].iter().zip(ENDS_CHOICES).map(|(value, words)| SheetChoice { value: (*value).into(), words: words.into() }).collect(),
        times_title: TIMES.into(),
        count_max: COUNT_MAX,
        until_title: UNTIL.into(),
        words: custom.words_in(start, week_start),
        done: DONE.into(),
        cancel: CANCEL.into(),
        chosen: chosen_of(custom, start),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn the_choices_name_a_custom_rule_and_mark_the_one_now() {
        let start = date(2027, 2, 3); // A Wednesday.
        let zone = TimeZone::UTC;
        let none = choices(start, Weekday::Monday, None, &zone);
        assert_eq!(none.first().map(|act| (act.act.as_str(), act.on)), Some(("none", true)));
        assert_eq!(none.last().map(|act| act.title.as_str()), Some(CUSTOM_CHOICE));
        let weekly = choices(start, Weekday::Monday, Some("FREQ=WEEKLY;BYDAY=WE"), &zone);
        assert!(weekly.iter().any(|act| act.on && act.title == "Every Week on Wednesday"), "{weekly:?}");
        let fortnight = choices(start, Weekday::Monday, Some("FREQ=WEEKLY;INTERVAL=2;BYDAY=WE"), &zone);
        let last = fortnight.last().expect("Custom…");
        assert!(last.on && last.title.ends_with('…') && last.title != CUSTOM_CHOICE, "{last:?}");
    }

    #[test]
    fn a_choice_makes_its_rule_and_custom_opens_the_page() {
        let start = date(2027, 2, 3);
        let zone = TimeZone::UTC;
        assert_eq!(rule_of_choice("none", start, Weekday::Monday, false, &zone), Some(None));
        assert_eq!(rule_of_choice("custom", start, Weekday::Monday, false, &zone), None);
        let daily = rule_of_choice("preset:0", start, Weekday::Monday, false, &zone).flatten().expect("a rule");
        assert!(daily.contains("FREQ=DAILY"), "{daily}");
    }

    #[test]
    fn the_page_keeps_the_start_day_and_holds_its_numbers() {
        let start = date(2027, 2, 3);
        let chosen = RepeatChosen { frequency: "weekly".into(), interval: 9000, days: vec!["TU".into()], monthly: "date".into(), ends: "after".into(), count: 0, until: String::new() };
        let custom = custom_of(&chosen, start);
        assert_eq!(custom.days, vec![Weekday::Tuesday, Weekday::Wednesday], "the start's day is always one");
        assert_eq!(custom.interval, Frequency::Weekly.interval_max());
        assert_eq!(custom.ends, Ends::After(1));
        let page = page(&custom, start, Weekday::Monday);
        assert_eq!(page.days.len(), 7);
        assert!(page.days.iter().any(|day| day.value == "WE" && day.on && day.locked));
        assert!(page.monthly.is_empty(), "a weekly rule shows no monthly row");
        assert_eq!(chosen_of(&custom_of(&page.chosen, start), start), page.chosen, "a page read back is the same choice");
    }
}
