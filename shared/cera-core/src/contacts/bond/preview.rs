//! What making the bond would do, read from the two accounts' stores alone (no request), in the words the windows show
//! before the person confirms.

use std::collections::HashSet;

use super::run::listed;
use super::{FIRST_COPY_BATCH, FIRST_COPY_GAP, OwnContacts, contacts, main_mark};
use crate::core::OpenAccount;
use crate::mail::MailError;

/// When the main side has few contacts and the follower many, the preview asks whether the other was meant: the
/// follower holds more than this many times the main account's, and at least [`FEW_AND_MANY`]`.1` more.
pub const FEW_AND_MANY: (usize, usize) = (2, 20);

/// One account of the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub label: String,
    pub contacts: usize,
}

/// What the bond of `main` and `follower` would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub main: Side,
    pub follower: Side,
    /// The main account's contacts that one of the follower's holds an address of already.
    pub already_there: usize,
    /// Cera's copies of the main account's contacts the follower holds from before (a bond turned off with its copies
    /// kept, or a reinstall): copies again, not its own.
    pub copies_found: usize,
    /// The follower's own contacts, and how many of them match one of the main account's by address.
    pub own: usize,
    pub own_matched: usize,
    /// Pictures on the web the backup fetches first (those the stores do not keep), both accounts.
    pub pictures_to_fetch: usize,
    /// Contacts whose cards the stores do not hold yet, fetched by the backup first.
    pub cards_missing: usize,
}

impl Preview {
    /// The direction in words: "Private → Work. Cera's copies follow Private".
    pub fn direction(&self) -> String {
        format!("{} → {}. Cera's copies follow {}", self.main.label, self.follower.label, self.main.label)
    }

    /// What is copied: "Private's 400 contacts are copied to Work, 30 of them there already by address".
    pub fn copied(&self) -> String {
        let main = &self.main;
        let mut line = match main.contacts {
            1 => format!("{}'s 1 contact is copied to {}", main.label, self.follower.label),
            n => format!("{}'s {n} contacts are copied to {}", main.label, self.follower.label),
        };
        if self.already_there > 0 {
            line.push_str(&format!(", {} of them there already by address", self.already_there));
        }
        line
    }

    /// Said when the side with few contacts is taken as the main one over a side with many: "Private has 20 contacts
    /// and Work has 400. Did you mean Work as the main account?"
    pub fn call_out(&self) -> Option<String> {
        let (main, follower) = (self.main.contacts, self.follower.contacts - self.copies_found.min(self.follower.contacts));
        let (times, more) = FEW_AND_MANY;
        (follower > main * times && follower >= main + more).then(|| {
            format!(
                "{} has {} and {} has {follower}. Did you mean {} as the main account?",
                self.main.label,
                contacts(main),
                self.follower.label,
                self.follower.label
            )
        })
    }

    /// The follower's own contacts, when it has any: "Work has 12 contacts of its own".
    pub fn own_line(&self) -> Option<String> {
        (self.own > 0).then(|| format!("{} has {} of its own", self.follower.label, contacts(self.own)))
    }

    /// What `choice` does with them, in words beside it.
    pub fn own_choice_line(&self, choice: OwnContacts) -> String {
        let (main, follower) = (&self.main.label, &self.follower.label);
        match choice {
            OwnContacts::BringIntoMain if self.own_matched > 0 => format!(
                "Copied into {main}, matched by address so no one is there twice ({} there already), then back to {follower} as copies",
                self.own_matched
            ),
            OwnContacts::BringIntoMain => format!("Copied into {main}, then back to {follower} as copies"),
            OwnContacts::Delete => format!("Deleted from {follower}, which then holds exactly what {main} gives it"),
        }
    }

    /// The choices for the follower's own contacts, the default first: none when it has none.
    pub fn own_choices(&self) -> Vec<(OwnContacts, String)> {
        if self.own == 0 {
            return Vec::new();
        }
        [OwnContacts::BringIntoMain, OwnContacts::Delete].into_iter().map(|choice| (choice, choice.title(&self.main.label, &self.follower.label))).collect()
    }

    /// The copies found from before, when there are any.
    pub fn copies_found_line(&self) -> Option<String> {
        (self.copies_found > 0).then(|| {
            format!("{} holds {} from an earlier bond: they are copies again", self.follower.label, match self.copies_found {
                1 => "1 of Cera's copies".to_owned(),
                n => format!("{n} of Cera's copies"),
            })
        })
    }

    /// The backup, before anything: "Private and Work are backed up first, every contact with its picture".
    pub fn backup_line(&self) -> String {
        let mut line = format!("{} and {} are backed up first, every contact with its picture", self.main.label, self.follower.label);
        if self.pictures_to_fetch > 0 || self.cards_missing > 0 {
            let mut fetched = Vec::new();
            if self.cards_missing > 0 {
                fetched.push(format!("{} details", contacts(self.cards_missing)));
            }
            if self.pictures_to_fetch > 0 {
                fetched.push(match self.pictures_to_fetch {
                    1 => "1 picture".to_owned(),
                    n => format!("{n} pictures"),
                });
            }
            line.push_str(&format!(" ({} fetched for it)", fetched.join(" and ")));
        }
        line
    }
}

/// "Five", "twelve", "40": a count in words up to twelve.
fn count_word(count: usize) -> String {
    const WORDS: [&str; 13] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    WORDS.get(count).map_or_else(|| count.to_string(), |word| (*word).to_owned())
}

/// How long `minutes` is, to five minutes below an hour and to a half hour from an hour on: "about 20 minutes", "about an hour", "about an
/// hour and a half", "about 3 hours".
fn about(minutes: u64) -> String {
    if minutes < 60 {
        return format!("about {} minutes", ((minutes + 2) / 5 * 5).max(5));
    }
    let halves = (minutes + 15) / 30;
    let (hours, half) = (halves / 2, halves % 2 == 1);
    match (hours, half) {
        (1, false) => "about an hour".to_owned(),
        (1, true) => "about an hour and a half".to_owned(),
        (hours, false) if hours < 48 => format!("about {hours} hours"),
        (hours, true) if hours < 48 => format!("about {hours} hours and a half"),
        (hours, _) => format!("about {} days", (hours + 12) / 24),
    }
}

impl Preview {
    /// How long the first copy takes at its pace, said first: "Takes about an hour and a half". None when there is
    /// nothing to copy.
    pub fn pace_title(&self) -> Option<String> {
        let requests = self.main.contacts.div_ceil(FIRST_COPY_BATCH);
        (requests > 0).then(|| {
            if requests == 1 {
                "Takes a moment".to_owned()
            } else {
                let minutes = u64::try_from(requests).unwrap_or(u64::MAX).saturating_mul(FIRST_COPY_GAP.as_secs()) / 60;
                format!("Takes {}", about(minutes))
            }
        })
    }

    /// The pace under it: "Five contacts a minute, nearest first. You will not see it: Cera shows Private's list".
    pub fn pace_detail(&self) -> String {
        let per_minute = FIRST_COPY_BATCH * 60 / usize::try_from(FIRST_COPY_GAP.as_secs()).unwrap_or(1).max(1);
        let mut line = format!("{} a minute, nearest first. You will not see it: Cera shows {}'s list", capital(&format!("{} contacts", count_word(per_minute))), self.main.label);
        if per_minute == 1 {
            line = line.replacen("1 contacts", "1 contact", 1);
        }
        line
    }

    /// Both in one line, for a window that has one place for it: "Takes about an hour and a half; five contacts a
    /// minute, nearest first".
    pub fn pace_line(&self) -> Option<String> {
        let per_minute = FIRST_COPY_BATCH * 60 / usize::try_from(FIRST_COPY_GAP.as_secs()).unwrap_or(1).max(1);
        self.pace_title().map(|title| format!("{title}; {} contacts a minute, nearest first", count_word(per_minute)))
    }
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// What the bond of `main` (labelled `main_label`) and `follower` would do, from the stores alone.
pub async fn preview(main: &OpenAccount, main_label: &str, follower: &OpenAccount, follower_label: &str) -> Result<Preview, MailError> {
    let mains = listed(main).await?;
    let theirs = listed(follower).await?;
    let mark = main_mark(&main.user_id);
    let fold = |email: &String| email.trim().to_lowercase();
    let main_addresses: HashSet<String> = mains.iter().flat_map(|contact| contact.emails.iter().map(fold)).collect();
    let their_addresses: HashSet<String> = theirs.iter().flat_map(|contact| contact.emails.iter().map(fold)).collect();
    let (copies, own): (Vec<_>, Vec<_>) = theirs.iter().partition(|contact| contact.uid.starts_with(&mark));
    Ok(Preview {
        main: Side { label: main_label.to_owned(), contacts: mains.len() },
        follower: Side { label: follower_label.to_owned(), contacts: theirs.len() },
        already_there: mains.iter().filter(|contact| contact.emails.iter().any(|email| their_addresses.contains(&fold(email)))).count(),
        copies_found: copies.len(),
        own: own.len(),
        own_matched: own.iter().filter(|contact| contact.emails.iter().any(|email| main_addresses.contains(&fold(email)))).count(),
        pictures_to_fetch: main.web_pictures_to_fetch().await? + follower.web_pictures_to_fetch().await?,
        cards_missing: main.contacts_without_cards().await? + follower.contacts_without_cards().await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(main: usize, follower: usize) -> Preview {
        Preview {
            main: Side { label: "Private".to_owned(), contacts: main },
            follower: Side { label: "Work".to_owned(), contacts: follower },
            already_there: 0,
            copies_found: 0,
            own: follower,
            own_matched: 0,
            pictures_to_fetch: 0,
            cards_missing: 0,
        }
    }

    #[test]
    fn the_preview_says_the_direction_and_what_is_copied() {
        let mut shown = preview(400, 12);
        assert_eq!(shown.direction(), "Private → Work. Cera's copies follow Private");
        assert_eq!(shown.copied(), "Private's 400 contacts are copied to Work");
        shown.already_there = 30;
        assert_eq!(shown.copied(), "Private's 400 contacts are copied to Work, 30 of them there already by address");
        assert_eq!(shown.own_line().as_deref(), Some("Work has 12 contacts of its own"));
        let choices: Vec<String> = shown.own_choices().into_iter().map(|(_, title)| title).collect();
        assert_eq!(choices, ["Bring Them Into Private", "Delete Them from Work"]);
        assert_eq!(shown.own_choice_line(OwnContacts::Delete), "Deleted from Work, which then holds exactly what Private gives it");
        shown.own_matched = 3;
        assert_eq!(
            shown.own_choice_line(OwnContacts::BringIntoMain),
            "Copied into Private, matched by address so no one is there twice (3 there already), then back to Work as copies"
        );
        assert_eq!(shown.backup_line(), "Private and Work are backed up first, every contact with its picture");
        shown.pictures_to_fetch = 3;
        assert_eq!(shown.backup_line(), "Private and Work are backed up first, every contact with its picture (3 pictures fetched for it)");
        assert!(preview(400, 0).own_choices().is_empty(), "nothing to choose with none of its own");
    }

    #[test]
    fn the_preview_says_how_long_the_first_copy_takes_at_its_pace() {
        let title = |contacts| preview(contacts, 0).pace_title();
        assert_eq!(title(0), None, "nothing to copy, nothing to wait for");
        assert_eq!(title(7).as_deref(), Some("Takes a moment"), "one request");
        assert_eq!(title(25).as_deref(), Some("Takes about 5 minutes"), "three requests, two minutes each");
        assert_eq!(title(100).as_deref(), Some("Takes about 20 minutes"));
        assert_eq!(title(400).as_deref(), Some("Takes about an hour and a half"), "forty requests, eighty minutes");
        assert_eq!(title(300).as_deref(), Some("Takes about an hour"));
        assert_eq!(title(1000).as_deref(), Some("Takes about 3 hours and a half"));
        assert_eq!(title(20000).as_deref(), Some("Takes about 3 days"));
        let shown = preview(400, 0);
        assert_eq!(shown.pace_detail(), "Five contacts a minute, nearest first. You will not see it: Cera shows Private's list");
        assert_eq!(shown.pace_line().as_deref(), Some("Takes about an hour and a half; five contacts a minute, nearest first"));
    }

    #[test]
    fn few_contacts_on_the_main_side_and_many_on_the_other_is_called_out() {
        assert_eq!(
            preview(20, 400).call_out().as_deref(),
            Some("Private has 20 contacts and Work has 400. Did you mean Work as the main account?")
        );
        assert_eq!(preview(0, 25).call_out().as_deref(), Some("Private has 0 contacts and Work has 25. Did you mean Work as the main account?"));
        assert_eq!(preview(400, 20).call_out(), None);
        assert_eq!(preview(100, 150).call_out(), None, "not twice as many");
        assert_eq!(preview(5, 12).call_out(), None, "too few to matter");
        let mut found = preview(20, 400);
        found.copies_found = 390;
        assert_eq!(found.call_out(), None, "Cera's own copies are not the follower's");
    }
}
