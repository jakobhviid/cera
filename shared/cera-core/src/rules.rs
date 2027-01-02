//! An account's Mail Rules as forms the core holds (DESIGN.md, "Settings and Preferences", Accounts, Mail Rules):
//! Blocked Senders, a signature for each address, the Auto-Reply and the Filters (listed, built with the web app's
//! builder or written in Sieve). The Mac draws each as rows of a sheet ([`cera_wire::views::View::Rules`], answered as
//! `Rows::Settings`); every word, choice, order, what is shown for a duration or a field, and what Save checks is
//! here, so GNOME's Preferences and the Mac's Settings say and do the same, and the app only draws a control for each
//! kind of control the core says and sends a change back by the row's setting name (`rules/<session>/<key>`).
//!
//! A form is a plain value: [`Form::rows`] says what it shows now, [`Form::set`] takes a change of one control. What
//! asks Proton (reading the list, Save, Unblock, Delete) is `remote::rules`'s, which reads the answer into the form and
//! says its rows again. A form asks Proton nothing itself.

use cera_wire::messages::{Question, Value};
use cera_wire::views::{Choice, Control, MenuAct, SettingsRow, Slot};

pub mod acts;
pub mod blocked;
pub mod copy;
pub mod filters;
pub mod places;
pub mod reply;
pub mod signatures;

/// The page every row of a form is on.
pub const PAGE: &str = "rules";

/// What a change names for the form `session`'s control `key`.
pub fn setting(session: u64, key: &str) -> String {
    format!("rules/{session}/{key}")
}

/// The session and the key a change's setting names, where it names a form's control.
pub fn parse(setting: &str) -> Option<(u64, &str)> {
    let rest = setting.strip_prefix("rules/")?;
    let (session, key) = rest.split_once('/')?;
    Some((session.parse().ok()?, key))
}

/// The kinds of form an app opens (`View::Rules`' `what`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Blocked,
    Signatures,
    Signature,
    AutoReply,
    Filters,
    Filter,
    Sieve,
    /// Turning Copy Contacts To on for the follower the form is opened for: the preview.
    CopyOn,
    /// Turning it off.
    CopyOff,
    /// An account's folders and labels.
    Folders,
    /// One folder or label, by its ID.
    Place,
    NewFolder,
    NewLabel,
}

impl Kind {
    pub fn of(what: &str) -> Option<Self> {
        Some(match what {
            "blocked" => Self::Blocked,
            "signatures" => Self::Signatures,
            "signature" => Self::Signature,
            "auto-reply" => Self::AutoReply,
            "filters" => Self::Filters,
            "filter" => Self::Filter,
            "sieve" => Self::Sieve,
            "copy" => Self::CopyOn,
            "copy-off" => Self::CopyOff,
            "folders" => Self::Folders,
            "place" => Self::Place,
            "new-folder" => Self::NewFolder,
            "new-label" => Self::NewLabel,
            _ => return None,
        })
    }
}

/// A form's rows as it makes them.
pub struct Rows {
    session: u64,
    group: String,
    rows: Vec<SettingsRow>,
}

impl Rows {
    pub fn new(session: u64) -> Self {
        Self { session, group: String::new(), rows: Vec::new() }
    }

    /// The heading of the rows that follow.
    pub fn group(&mut self, title: impl Into<String>) -> &mut Self {
        self.group = title.into();
        self
    }

    pub fn setting(&self, key: &str) -> String {
        setting(self.session, key)
    }

    pub fn finish(self) -> Vec<SettingsRow> {
        self.rows
    }

    fn slot(control: Control) -> Slot {
        Slot { account: None, label: None, control }
    }

    /// A row with `slots` (each may be labelled).
    pub fn slots(&mut self, key: &str, title: &str, meaning: &str, slots: Vec<Slot>) -> &mut Self {
        self.rows.push(SettingsRow {
            key: format!("rules:{key}"),
            page: PAGE.to_owned(),
            head: false,
            group: self.group.clone(),
            title: title.to_owned(),
            setting: self.setting(key),
            meaning: meaning.to_owned(),
            proton: None,
            mark: None,
            slots,
        });
        self
    }

    pub fn row(&mut self, key: &str, title: &str, meaning: &str, control: Control) -> &mut Self {
        self.slots(key, title, meaning, vec![Self::slot(control)])
    }

    pub fn note(&mut self, key: &str, title: &str, words: &str) -> &mut Self {
        self.row(key, title, "", Control::Note { words: words.to_owned() })
    }

    /// Words alone, under the group's heading.
    pub fn said(&mut self, key: &str, words: &str) -> &mut Self {
        self.slots(key, "", words, Vec::new())
    }

    pub fn switch(&mut self, key: &str, title: &str, meaning: &str, on: bool) -> &mut Self {
        self.row(key, title, meaning, Control::Switch { on, words: None })
    }

    pub fn choice(&mut self, key: &str, title: &str, meaning: &str, options: Vec<Choice>, selected: &str) -> &mut Self {
        self.row(key, title, meaning, Control::Choice { options, selected: selected.to_owned() })
    }

    pub fn text(&mut self, key: &str, title: &str, value: &str, placeholder: &str) -> &mut Self {
        self.row(key, title, "", Control::Text { value: value.to_owned(), placeholder: placeholder.to_owned() })
    }

    pub fn area(&mut self, key: &str, title: &str, meaning: &str, value: &str, mono: bool) -> &mut Self {
        self.row(key, title, meaning, Control::Area { value: value.to_owned(), placeholder: String::new(), mono })
    }

    pub fn date(&mut self, key: &str, title: &str, value: &str) -> &mut Self {
        self.row(key, title, "", Control::Date { value: value.to_owned() })
    }

    /// A time of day as two steppers, hours and minutes, each its own slot.
    pub fn time(&mut self, key: &str, title: &str, time: jiff::civil::Time) -> &mut Self {
        // Each stepper's change names its own part in the slot's account: `hours` or `minutes`, after the row's key.
        let stepper = |label: &str, value: i8, max: i64| Slot {
            account: Some(label.to_lowercase()),
            label: Some(label.to_owned()),
            control: Control::Stepper { value: i64::from(value), min: 0, max, step: 1, unit: String::new() },
        };
        self.slots(key, title, "", vec![stepper("Hours", time.hour(), 23), stepper("Minutes", time.minute(), 59)])
    }

    /// A button that does the row's one thing, asking first where it has a question.
    pub fn press(&mut self, key: &str, title: &str, meaning: &str, label: &str, destructive: bool, asks: Option<Question>) -> &mut Self {
        self.row(key, title, meaning, Control::Button { title: label.to_owned(), act: None, url: None, words: None, destructive, asks })
    }

    /// The form's Save: pressed, it does the form's one thing, and the sheet closes where that is done (`act` `save`).
    pub fn save(&mut self, label: &str) -> &mut Self {
        self.row("save", "", "", Control::Button { title: label.to_owned(), act: Some("save".to_owned()), url: None, words: None, destructive: false, asks: None })
    }

    /// One answer of a question put in a form: a button that does the act the key names and closes the form where the
    /// core did it (`act` `save`), `destructive` drawn as such.
    pub fn answer(&mut self, key: &str, label: &str, destructive: bool) -> &mut Self {
        self.answer_asking(key, label, destructive, None)
    }

    /// [`Rows::answer`] that asks first.
    pub fn answer_asking(&mut self, key: &str, label: &str, destructive: bool, asks: Option<Question>) -> &mut Self {
        self.row(key, "", "", Control::Button { title: label.to_owned(), act: Some("save".to_owned()), url: None, words: None, destructive, asks })
    }

    /// A button that opens another form (`act` is `open:<what>` or `open:<what>:<id>`), or Proton's page (`open-url`).
    pub fn opens(&mut self, key: &str, title: &str, meaning: &str, label: &str, act: &str, url: Option<&str>) -> &mut Self {
        self.row(
            key,
            title,
            meaning,
            Control::Button { title: label.to_owned(), act: Some(act.to_owned()), url: url.map(str::to_owned), words: None, destructive: false, asks: None },
        )
    }

    /// A switch and a menu of acts after it, for a row that is a thing of a list.
    pub fn listed(&mut self, key: &str, title: &str, meaning: &str, on: bool, menu: Vec<MenuAct>) -> &mut Self {
        self.slots(
            key,
            title,
            meaning,
            vec![
                Slot { account: None, label: Some(format!("{title} on")), control: Control::Switch { on, words: None } },
                Slot { account: None, label: None, control: Control::Menu { title: "More".to_owned(), items: menu } },
            ],
        )
    }

    /// An act of a menu: pressing it is a change of `key`.
    pub fn act(&self, key: &str, title: &str, enabled: bool, destructive: bool, asks: Option<Question>, separator: bool) -> MenuAct {
        MenuAct { title: title.to_owned(), setting: self.setting(key), act: None, enabled, destructive, asks, separator }
    }

    /// An item of a menu that opens another form (`act` is `open:<what>:<id>`).
    pub fn opens_act(&self, title: &str, act: &str) -> MenuAct {
        MenuAct { title: title.to_owned(), setting: String::new(), act: Some(act.to_owned()), enabled: true, destructive: false, asks: None, separator: false }
    }
}

/// A question asked before an act.
pub fn question(title: &str, words: &str, confirm: &str) -> Question {
    Question { title: title.to_owned(), words: words.to_owned(), confirm: confirm.to_owned(), cancel: "Cancel".to_owned(), destructive: false }
}

pub fn choices<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<Choice> {
    pairs.into_iter().map(|(key, title)| Choice { key: key.to_owned(), title: title.to_owned() }).collect()
}

/// A form an app has open.
pub enum Form {
    Blocked(blocked::Blocked),
    Signatures(signatures::Signatures),
    Signature(signatures::Signature),
    Reply(Box<reply::Reply>),
    Filters(Box<filters::List>),
    Filter(Box<filters::Builder>),
    Sieve(filters::Script),
    CopyOn(Box<copy::TurnOn>),
    CopyOff(copy::TurnOff),
    Folders(Box<places::List>),
    Place(Box<places::Editor>),
}

impl Form {
    /// The heading of the form's sheet.
    pub fn title(&self) -> String {
        match self {
            Self::Blocked(_) => blocked::TITLE.to_owned(),
            Self::Signatures(_) => signatures::TITLE.to_owned(),
            Self::Signature(form) => form.address.email.clone(),
            Self::Reply(_) => reply::TITLE.to_owned(),
            Self::Filters(_) => filters::FILTERS.to_owned(),
            Self::Filter(form) => form.title().to_owned(),
            Self::Sieve(form) => form.title().to_owned(),
            Self::CopyOn(form) => form.title(),
            Self::CopyOff(form) => form.title(),
            Self::Folders(_) => places::TITLE.to_owned(),
            Self::Place(form) => form.title(),
        }
    }

    /// Whether the form is a folder's or label's editor.
    pub fn is_place(&self) -> bool {
        matches!(self, Self::Place(_))
    }

    /// What leaving the form is called, where it is a question put to the person (Cancel); empty where leaving is simply
    /// done (Done, or Back over another form).
    pub fn leave(&self) -> &'static str {
        match self {
            Self::CopyOn(_) | Self::CopyOff(_) | Self::Place(_) => copy::CANCEL,
            _ => "",
        }
    }

    /// What the form shows now: a head row with the sheet's title, then the rows.
    pub fn rows(&self, session: u64) -> Vec<SettingsRow> {
        let head = SettingsRow {
            key: "rules:head".to_owned(),
            page: PAGE.to_owned(),
            head: true,
            group: String::new(),
            title: self.title(),
            setting: String::new(),
            meaning: self.leave().to_owned(),
            proton: None,
            mark: None,
            slots: Vec::new(),
        };
        std::iter::once(head).chain(self.body(session)).collect()
    }

    fn body(&self, session: u64) -> Vec<SettingsRow> {
        match self {
            Self::Blocked(form) => form.rows(session),
            Self::Signatures(form) => form.rows(session),
            Self::Signature(form) => form.rows(session),
            Self::Reply(form) => form.rows(session),
            Self::Filters(form) => form.rows(session),
            Self::Filter(form) => form.rows(session),
            Self::Sieve(form) => form.rows(session),
            Self::CopyOn(form) => form.rows(session),
            Self::CopyOff(form) => form.rows(session),
            Self::Folders(form) => form.rows(session),
            Self::Place(form) => form.rows(session),
        }
    }

    /// A control's change, kept in the form: none where the control is a button (its act is `remote::rules`'s).
    pub fn set(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match self {
            Self::Blocked(_) | Self::Signatures(_) | Self::Filters(_) | Self::CopyOff(_) | Self::Folders(_) => Err("That is not a control of this form.".to_owned()),
            Self::CopyOn(form) => form.set(key, value),
            Self::Place(form) => form.set(key, value),
            Self::Signature(form) => form.set(key, value),
            Self::Reply(form) => form.set(key, value),
            Self::Filter(form) => form.set(key, value),
            Self::Sieve(form) => form.set(key, value),
        }
    }
}

/// The text a [`Value::Text`] holds.
pub(crate) fn text_of(value: &Value) -> Result<&str, String> {
    match value {
        Value::Text(text) => Ok(text),
        _ => Err("That control takes text.".to_owned()),
    }
}

pub(crate) fn on_of(value: &Value) -> Result<bool, String> {
    match value {
        Value::Switch(on) => Ok(*on),
        _ => Err("That control is a switch.".to_owned()),
    }
}

pub(crate) fn choice_of(value: &Value) -> Result<&str, String> {
    match value {
        Value::Choice(key) => Ok(key),
        _ => Err("That control is a choice.".to_owned()),
    }
}

pub(crate) fn number_of(value: &Value) -> Result<i64, String> {
    match value {
        Value::Number(number) => Ok(*number),
        _ => Err("That control takes a number.".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_names_its_form_and_its_control() {
        assert_eq!(setting(7, "conditions/0/field"), "rules/7/conditions/0/field");
        assert_eq!(parse("rules/7/conditions/0/field"), Some((7, "conditions/0/field")));
        assert_eq!(parse("rules/x/save"), None);
        assert_eq!(parse("keep-running"), None);
    }

    #[test]
    fn the_forms_an_app_can_open_are_named() {
        for what in ["blocked", "signatures", "signature", "auto-reply", "filters", "filter", "sieve", "copy", "copy-off", "folders", "place", "new-folder", "new-label"] {
            assert!(Kind::of(what).is_some(), "{what}");
        }
        assert_eq!(Kind::of("folder"), None);
    }
}
