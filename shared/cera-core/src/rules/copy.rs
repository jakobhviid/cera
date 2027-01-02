//! Copy Contacts To's two questions as forms (DESIGN.md, "Sync"): **turning it on**, whose preview is the confirm step
//! ("Copy Private’s Contacts to Work?", drawn from the stores with no request, Back Up and Copy as the answer and what
//! becomes of the follower's own contacts as its one choice), and **turning it off** (Keep Them as Ordinary Cards,
//! Remove the Copies, asked for the follower's copies). GNOME's Preferences asks both in an `AdwAlertDialog` and the Mac
//! in a sheet over Settings, each drawn from these rows ([`View::Rules`](cera_wire::views::View::Rules)). The words are
//! [`crate::contacts::bond::say`]'s and [`crate::contacts::bond::Preview`]'s. A form asks Proton nothing itself: what
//! each answer does is `remote::sync`'s, the bond's own calls.

use cera_wire::messages::Value;
use cera_wire::views::SettingsRow;

use super::Rows;
use crate::contacts::bond::{Leave, OwnContacts, Preview, say};

/// The key of the choice of what becomes of the follower's own contacts.
pub const OWN: &str = "own";

/// The keys of Turn Off's two answers.
pub const KEEP: &str = "keep";
pub const REMOVE: &str = "remove";

/// What to leave the sheet with, in the head's words: the form is a question, so leaving it is Cancel.
pub const CANCEL: &str = "Cancel";

/// Turning Copy Contacts To on: the preview and the choice made so far.
#[derive(Clone, Debug)]
pub struct TurnOn {
    pub preview: Preview,
    pub own: OwnContacts,
}

impl TurnOn {
    pub fn new(preview: Preview) -> Self {
        Self { preview, own: OwnContacts::default() }
    }

    pub fn title(&self) -> String {
        say::copy_heading(&self.preview.main.label, &self.preview.follower.label)
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let preview = &self.preview;
        let mut rows = Rows::new(session);
        if let Some(call_out) = preview.call_out() {
            rows.said("call-out", &call_out);
        }
        rows.said("direction", &preview.direction());
        rows.said("copied", &preview.copied());
        if let Some(found) = preview.copies_found_line() {
            rows.said("found", &found);
        }
        rows.said("backup", &preview.backup_line());
        if let Some(title) = preview.pace_title() {
            rows.said("pace", &title);
            rows.said("pace-detail", &preview.pace_detail());
        }
        if let Some(line) = preview.own_line() {
            let options = preview.own_choices().into_iter().map(|(choice, title)| (choice.key(), title)).collect::<Vec<_>>();
            let choices = super::choices(options.iter().map(|(key, title)| (*key, title.as_str())));
            rows.choice(OWN, &line, &preview.own_choice_line(self.own), choices, self.own.key());
        }
        rows.save(say::COPY_RESPONSE);
        rows.finish()
    }

    /// A change of the choice of what becomes of the follower's own contacts.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        if key != OWN {
            return Err("That is not a control of this form.".to_owned());
        }
        let key = super::choice_of(value)?;
        match self.preview.own_choices().into_iter().find(|(choice, _)| choice.key() == key) {
            Some((chosen, _)) => {
                self.own = chosen;
                Ok(())
            }
            None => Err("That is not a choice here.".to_owned()),
        }
    }
}

/// Turning Copy Contacts To off for a follower: whom its copies are of, and what the answers are.
#[derive(Clone, Debug)]
pub struct TurnOff {
    pub label: String,
    /// The account whose contacts the copies are of.
    pub recorded: String,
}

impl TurnOff {
    pub fn title(&self) -> String {
        say::off_heading(&self.label)
    }

    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let mut rows = Rows::new(session);
        rows.said("about", &say::off_body(&self.label, &self.recorded));
        rows.answer(KEEP, Leave::KeepCopies.title(), false);
        rows.answer(REMOVE, Leave::RemoveCopies.title(), true);
        rows.finish()
    }

    /// The answer a press names.
    pub fn leave_of(key: &str) -> Option<Leave> {
        match key {
            KEEP => Some(Leave::KeepCopies),
            REMOVE => Some(Leave::RemoveCopies),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::bond::Side;
    use cera_wire::views::Control;

    fn preview(own: usize) -> Preview {
        Preview {
            main: Side { label: "Private".to_owned(), contacts: 400 },
            follower: Side { label: "Work".to_owned(), contacts: 12 + own },
            already_there: 30,
            copies_found: 0,
            own,
            own_matched: 2,
            pictures_to_fetch: 0,
            cards_missing: 0,
        }
    }

    #[test]
    fn the_preview_is_the_confirm_step_with_its_words_and_one_choice_when_the_follower_has_contacts_of_its_own() {
        let mut form = TurnOn::new(preview(12));
        assert_eq!(form.title(), "Copy Private’s Contacts to Work?");
        let rows = form.rows(3);
        let said: Vec<&str> = rows.iter().filter(|row| row.slots.is_empty()).map(|row| row.meaning.as_str()).collect();
        assert_eq!(said[0], "Private → Work. Cera's copies follow Private");
        assert_eq!(said[1], "Private's 400 contacts are copied to Work, 30 of them there already by address");
        assert!(said[2].starts_with("Private and Work are backed up first"), "{said:?}");
        assert!(said.iter().any(|line| line.starts_with("Takes ")), "{said:?}");
        let own = rows.iter().find(|row| row.key == "rules:own").expect("the choice of their own contacts");
        assert_eq!(own.title, "Work has 12 contacts of its own");
        let Control::Choice { options, selected } = &own.slots[0].control else { panic!("a choice") };
        assert_eq!(options.iter().map(|option| option.title.as_str()).collect::<Vec<_>>(), ["Bring Them Into Private", "Delete Them from Work"]);
        assert_eq!(selected, "bring", "bringing them in is the default");
        assert!(own.meaning.starts_with("Copied into Private, matched by address"), "{}", own.meaning);
        let save = rows.last().expect("Save");
        assert!(matches!(&save.slots[0].control, Control::Button { title, act: Some(act), .. } if title == "Back Up and Copy" && act == "save"));

        form.set(OWN, &Value::Choice("delete".to_owned())).expect("chosen");
        assert_eq!(form.own, OwnContacts::Delete);
        let again = form.rows(3);
        let own = again.iter().find(|row| row.key == "rules:own").expect("choice");
        assert_eq!(own.meaning, "Deleted from Work, which then holds exactly what Private gives it");
        assert!(form.set(OWN, &Value::Choice("third".to_owned())).is_err(), "only the choices offered");
        assert_eq!(form.own, OwnContacts::Delete, "a refused choice changes nothing");
        assert!(form.set("other", &Value::Choice("bring".to_owned())).is_err());
    }

    #[test]
    fn a_follower_with_none_of_its_own_has_no_choice_and_the_side_with_few_contacts_is_called_out() {
        let mut few = preview(0);
        few.main.contacts = 20;
        few.follower.contacts = 400;
        let form = TurnOn::new(few);
        let rows = form.rows(1);
        assert!(rows.iter().all(|row| row.key != "rules:own"), "nothing of its own to choose about");
        assert_eq!(rows[0].meaning, "Private has 20 contacts and Work has 400. Did you mean Work as the main account?");
    }

    #[test]
    fn turning_off_asks_for_the_copies_in_two_answers() {
        let form = TurnOff { label: "Work".to_owned(), recorded: "Private".to_owned() };
        assert_eq!(form.title(), "Turn Off Copy Contacts To for Work?");
        let rows = form.rows(5);
        assert_eq!(rows[0].meaning, say::off_body("Work", "Private"));
        let titles: Vec<&str> = rows.iter().filter_map(|row| match &row.slots.first()?.control { Control::Button { title, .. } => Some(title.as_str()), _ => None }).collect();
        assert_eq!(titles, ["Keep Them as Ordinary Cards", "Remove the Copies"]);
        assert_eq!(TurnOff::leave_of("keep"), Some(Leave::KeepCopies));
        assert_eq!(TurnOff::leave_of("remove"), Some(Leave::RemoveCopies));
        assert_eq!(TurnOff::leave_of("save"), None);
    }
}
