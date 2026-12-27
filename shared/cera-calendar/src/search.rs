//! Searching the events (DESIGN.md, "The Calendar window", Search): which events a typed line finds, and how the
//! finds are laid out in days. What is searched are an event's title, place and notes; the line is read as words, each
//! of which must be in one of them (so "lunch cafe" finds "Lunch with Anna" at "Café Noir"), upper and lower case and
//! accents ignored, the Danish letters as `quick` reads them. The window gives the events it has (the weeks already
//! loaded, `cera_core`'s `loaded_occurrences`); nothing here asks anything.

use jiff::civil::Date;

use crate::quick::fold;

/// The words of a typed line, folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    words: Vec<String>,
}

impl Query {
    /// The line's words; none for a line with nothing in it.
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<String> = fold(text).split_whitespace().map(str::to_owned).collect();
        (!words.is_empty()).then_some(Self { words })
    }

    /// Whether every word is in `fields` (an event's title, place and notes), part of a word counting.
    pub fn matches(&self, fields: &[&str]) -> bool {
        let haystack = fields.iter().map(|field| fold(field)).collect::<Vec<_>>().join("\n");
        self.words.iter().all(|word| haystack.contains(word.as_str()))
    }
}

/// The finds in days: those from today on, nearest day first, then those before today, nearest (latest) first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Days {
    pub upcoming: Vec<(Date, Vec<usize>)>,
    pub earlier: Vec<(Date, Vec<usize>)>,
    /// How many finds `limit` left out.
    pub left_out: usize,
}

/// Lays out finds, each the first day of one (the finds in time order, so an event's place in `days` is its number in
/// the list), at most `limit` of them: the upcoming ones first, so a long past never hides what is next.
pub fn by_day(days: &[Date], today: Date, limit: usize) -> Days {
    let mut found = Days::default();
    let mut room = limit;
    let split = days.partition_point(|day| *day < today);
    let mut group = |range: std::ops::Range<usize>, backwards: bool, into: &mut Vec<(Date, Vec<usize>)>| {
        let mut order: Vec<usize> = range.collect();
        if backwards {
            order.reverse();
        }
        for at in order {
            if room == 0 {
                found.left_out += 1;
                continue;
            }
            room -= 1;
            match into.last_mut() {
                Some((day, hits)) if *day == days[at] => hits.push(at),
                _ => into.push((days[at], vec![at])),
            }
        }
    };
    let (mut upcoming, mut earlier) = (Vec::new(), Vec::new());
    group(split..days.len(), false, &mut upcoming);
    group(0..split, true, &mut earlier);
    // Earlier days are nearest first, but the events of one day stay in their time order.
    for (_, hits) in &mut earlier {
        hits.reverse();
    }
    found.upcoming = upcoming;
    found.earlier = earlier;
    found
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn every_word_must_be_found_in_the_title_the_place_or_the_notes() {
        let query = Query::new("lunch  CAFE").expect("words");
        assert!(query.matches(&["Lunch with Anna", "Café Noir", ""]), "case and accents do not matter");
        assert!(query.matches(&["Lunch", "", "at the café"]), "the words may be in different fields");
        assert!(!query.matches(&["Lunch with Anna", "Bistro", ""]));
        assert!(Query::new("lun").expect("a word").matches(&["Lunch"]), "part of a word");
        assert_eq!(Query::new("   "), None);
        assert!(Query::new("frokost bornehave").expect("words").matches(&["Frokost", "Børnehaven", ""]), "ø is o");
        assert!(Query::new("aeble").expect("a word").matches(&["Æblekage"]), "æ is ae");
    }

    #[test]
    fn finds_are_laid_out_upcoming_first_then_earlier_nearest_first() {
        let today = date(2026, 12, 27);
        let days = [
            date(2026, 11, 1),
            date(2026, 12, 1),
            date(2026, 12, 1),
            date(2026, 12, 27),
            date(2027, 1, 5),
            date(2027, 1, 5),
            date(2027, 3, 1),
        ];
        let laid = by_day(&days, today, 100);
        assert_eq!(laid.upcoming, [(date(2026, 12, 27), vec![3]), (date(2027, 1, 5), vec![4, 5]), (date(2027, 3, 1), vec![6])]);
        assert_eq!(laid.earlier, [(date(2026, 12, 1), vec![1, 2]), (date(2026, 11, 1), vec![0])], "the latest day first, a day in time order");
        assert_eq!(laid.left_out, 0);
    }

    #[test]
    fn a_limit_keeps_what_is_next_and_says_what_it_left_out() {
        let today = date(2026, 12, 27);
        let days: Vec<Date> = (0..10).map(|day| date(2026, 12, 20 + day)).collect();
        let laid = by_day(&days, today, 5);
        assert_eq!(laid.upcoming.iter().map(|(day, _)| day.day()).collect::<Vec<_>>(), [27, 28, 29]);
        assert_eq!(laid.earlier.iter().map(|(day, _)| day.day()).collect::<Vec<_>>(), [26, 25]);
        assert_eq!(laid.left_out, 5);
        assert_eq!(by_day(&[], today, 5), Days::default());
    }
}
