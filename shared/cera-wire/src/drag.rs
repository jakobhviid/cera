//! Drag and drop between Cera's apps and out to others (`docs/design/drag-and-drop.md`): what a drag carries in Cera's
//! own pasteboard type, what it gives other apps, and what a drop of Cera's items means, every word and rule the
//! core's (`cera_core::remote::drag`).
//!
//! Cera's own type ([`ITEMS_TYPE`], one pasteboard item for each thing dragged) holds the item's kind, its account and
//! its key in the app it came from, and nothing the store can give (section 1, rule 8): moving 200 messages decrypts
//! nothing, and a drop asks the core for what it needs. An app puts the core's [`DragAnswer::Out`] `carried` strings
//! on the pasteboard as they are and hands them back as they are; only the core reads them ([`Carried`]).

use serde::{Deserialize, Serialize};

use crate::composer::RecipientField;

/// Cera's own pasteboard type between its apps: on the Mac a UTType each app declares, as GNOME's private
/// `application/x-cera-items`.
pub const ITEMS_TYPE: &str = "dev.hviid.cera.items";

/// What is dragged: Mail's list rows, Calendar's events, Contacts' rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DragKind {
    Messages,
    Events,
    Contacts,
    /// A recipient token of a composer's field: its key is `<composer>/<field>/<at>` ([`recipient_key`]).
    Recipients,
}

/// The key of a recipient token dragged out of a composer: the composer, its field, the token's place in it and what it
/// writes (`Anna Berg <anna@example.com>`, the core's own words for it), as `/`-separated parts.
pub fn recipient_key(composer: u64, field: RecipientField, at: u32, text: &str) -> String {
    let field = match field {
        RecipientField::To => "to",
        RecipientField::Cc => "cc",
        RecipientField::Bcc => "bcc",
    };
    format!("{composer}/{field}/{at}/{text}")
}

/// A recipient token's key read back: the composer, its field, the token's place and what it writes.
pub fn read_recipient_key(key: &str) -> Option<(u64, RecipientField, u32, &str)> {
    let mut parts = key.splitn(4, '/');
    let composer = parts.next()?.parse().ok()?;
    let field = match parts.next()? {
        "to" => RecipientField::To,
        "cc" => RecipientField::Cc,
        "bcc" => RecipientField::Bcc,
        _ => return None,
    };
    let at = parts.next()?.parse().ok()?;
    Some((composer, field, at, parts.next()?))
}

/// The key the person held down at a drop (rule 2 of the drag rules): ⌥ copies, ⌘ moves, read by the app from the
/// keyboard's state and said as one word, so the core alone decides what it means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DragModifier {
    #[default]
    Plain,
    /// ⌥ on the Mac.
    Copy,
    /// ⌘ on the Mac.
    Move,
}

/// One item in Cera's own type: its kind, its account's user ID, and its key in the app it came from (a Mail row's
/// key, an event's, a contact's row key).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub kind: DragKind,
    pub account: String,
    pub key: String,
}

impl Carried {
    /// As it goes on the pasteboard.
    pub fn write(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Read back from the pasteboard; none where it is not Cera's.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// What an app asks of a drag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "asks", rename_all = "kebab-case")]
pub enum DragRequest {
    /// A drag of `keys` (of `kind`) begins: what it carries and gives others ([`DragAnswer::Out`]). From the store
    /// alone: a drag that is cancelled, or dropped within Cera, asks Proton nothing and writes nothing.
    Out { kind: DragKind, keys: Vec<String> },
    /// The file `index` the drag out of `keys` named, as a receiving app asks for it: [`DragAnswer::File`], its bytes
    /// the answer's tail. Contacts' `.vcf` is made from the cards the store holds; an event's `.ics` from the store; a
    /// message's `.eml` reads its body as Save as File… does.
    File { kind: DragKind, keys: Vec<String>, index: u32 },
    /// Cera's items `carried` (as [`DragAnswer::Out`] gave them) over `onto` with `modifier` held: what a drop there
    /// would do, said while they hover ([`DragAnswer::Over`]). Asks nothing.
    Over {
        carried: Vec<String>,
        onto: DropOnto,
        #[serde(default)]
        modifier: DragModifier,
    },
    /// Cera's items `carried` dropped on `onto` with `modifier` held: [`DragAnswer::Dropped`], what the app does next.
    Drop {
        carried: Vec<String>,
        onto: DropOnto,
        #[serde(default)]
        modifier: DragModifier,
    },
    /// Files named `names` (their file names, all a drag over a window can tell) over `onto`: what a drop would do or why
    /// not, said while they hover ([`DragAnswer::Over`]). Asks nothing.
    Files { names: Vec<String>, onto: FilesOnto },
}

/// Where files from other apps hover, in the windows that take them (`docs/design/drag-and-drop.md`, section 7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "onto", rename_all = "kebab-case")]
pub enum FilesOnto {
    /// Calendar's grid or a calendar's row: `.ics` files are imported.
    Calendar,
    /// Contacts' list, or All Contacts: `.vcf` files are imported.
    ContactsList,
}

/// Where Cera's items are dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "onto", rename_all = "kebab-case")]
pub enum DropOnto {
    /// Calendar's grid at `at`: `YYYY-MM-DDTHH:MM` in the hours, a day `YYYY-MM-DD` on the all-day row or in Month.
    /// Contacts dropped there open the new event's card with them invited (answered through
    /// `CalendarRequest::Dropped`, since the card is Calendar's).
    Grid { at: String },
    /// A composer's recipient field: contacts become its tokens.
    Field { field: RecipientField },
    /// A composer's text or files: messages attached as `.eml`, an event's details added and its `.ics` attached.
    Composer,
    /// Mail's New Message: a new message to the contacts dropped.
    NewMessage,
    /// A row of Mail's sidebar, `key` as the sidebar names it (`crate::places`): Mail's rows move there, gain the label
    /// or are starred (`cera_core::drag::answer`), each account's rows to its own place. Dropped, the core does it.
    Place { key: String },
    /// A calendar of Calendar's sidebar, `calendar` as `<account>/<calendar>`: an event moves there, or is copied
    /// (`cera_core::drag::event_onto`). Dropped, the app asks [`crate::messages::CalendarRequest::Onto`].
    Calendar { calendar: String },
    /// Add People in the inspector of the event `key`: contacts are invited as Add People's typed addresses are.
    AddPeople { key: String },
    /// A composer's recipient field, for what a token or a contact is dropped on it: `composer` the one the field is in,
    /// whose tokens drag between its fields (moved) and to another's (copied).
    TokenField { composer: u64, field: RecipientField },
    /// A row of Contacts' sidebar, `key` as the sidebar names it: an account's heading (`account:<account>`) or a group
    /// (`group:<account>/<id>`). Contacts join a group of their own account and are copied to another's
    /// (`cera_core::drag::cards_onto`). Dropped, the app asks [`crate::messages::ContactsRequest::Onto`].
    Contacts { key: String },
}

/// The core's answer to a [`DragRequest`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum DragAnswer {
    /// What a drag carries and gives: `carried`, one string a thing dragged, for Cera's own type; `files`, each file it
    /// promises other apps, named as the core names them (fetched only when an app asks: [`DragRequest::File`]);
    /// `text`, its plain text; `title` and `badge`, the drag image's first line and count. `refused` where it does not
    /// go out of Cera (an expiring message, a draft): no files then, though it may still be dropped within Cera.
    Out {
        carried: Vec<String>,
        files: Vec<String>,
        text: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        badge: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refused: Option<String>,
    },
    /// A file asked for: its name, its bytes the frame's tail.
    File { name: String },
    /// What a drop would do (`words`), or why it cannot (`refused` true: `words` is the reason, shown while hovering).
    Over { words: String, refused: bool },
    /// What a drop on Calendar's grid would do, as [`DragAnswer::Over`], and the time the event it makes would take, for
    /// the ghost drawn there while contacts hover: `start` and `end` as the new event's seed has them
    /// (`YYYY-MM-DDTHH:MM`), the day alone (`YYYY-MM-DD`) when `all_day`.
    Ghost { words: String, start: String, end: String, all_day: bool },
    /// A drop done or begun: what the app does next.
    Dropped { then: DropThen },
    /// It cannot be done, and why.
    Refused { words: String },
}

/// What an app does once Cera's items are dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "then", rename_all = "kebab-case")]
pub enum DropThen {
    /// `text` finished in the recipient field as typed text is (`ComposerRequest::Finish`): its tokens.
    Tokens { field: RecipientField, text: String },
    /// Files attached to the composer as a drop of files is (`ComposerRequest::Attach`): `names` and `sizes` of the
    /// frame's tail, one after another; `text`, where there is some, inserted at the drop point first (an event's
    /// details).
    Attach {
        names: Vec<String>,
        sizes: Vec<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        said: String,
    },
    /// A route the app the drop was in takes as one the core carried to it (New Message to the contacts dropped).
    Route { route: crate::messages::Route },
    /// Done by the core already (Mail's rows moved, labelled or starred): `said` is the toast's words.
    Done { said: String },
    /// `text` the addresses to invite, the app sends as Add People's (`EventEdit::AddPeople`).
    People { text: String },
    /// The token `at` of `field` of `composer` moved to `to` (`ComposerRequest::Move`).
    Move { composer: u64, field: RecipientField, at: u32, to: RecipientField },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_carries_its_kind_account_and_key_alone() {
        let item = Carried { kind: DragKind::Contacts, account: "u1".into(), key: "u1/42".into() };
        assert_eq!(item.write(), r#"{"kind":"contacts","account":"u1","key":"u1/42"}"#);
        assert_eq!(Carried::read(&item.write()), Some(item));
        assert_eq!(Carried::read("Anna Berg <anna@example.com>"), None);
    }

    #[test]
    fn a_request_without_a_modifier_reads_as_plain_and_a_token_key_reads_back() {
        let old = r#"{"asks":"over","carried":[],"onto":{"onto":"composer"}}"#;
        assert_eq!(
            serde_json::from_str::<DragRequest>(old).expect("read"),
            DragRequest::Over { carried: Vec::new(), onto: DropOnto::Composer, modifier: DragModifier::Plain }
        );
        let key = recipient_key(7, RecipientField::Bcc, 2, "Anna Berg <a/b@example.com>");
        assert_eq!(read_recipient_key(&key), Some((7, RecipientField::Bcc, 2, "Anna Berg <a/b@example.com>")));
        assert_eq!(read_recipient_key("7/x/2/t"), None);
    }

    #[test]
    fn the_requests_and_answers_read_back() {
        let request = DragRequest::Over { carried: vec!["x".into()], onto: DropOnto::Field { field: RecipientField::Cc }, modifier: DragModifier::Copy };
        assert_eq!(serde_json::from_value::<DragRequest>(serde_json::to_value(&request).expect("JSON")).expect("read"), request);
        let answer = DragAnswer::Dropped {
            then: DropThen::Attach { names: vec!["a.eml".into()], sizes: vec![3], text: None, said: "Attached".into() },
        };
        assert_eq!(serde_json::from_value::<DragAnswer>(serde_json::to_value(&answer).expect("JSON")).expect("read"), answer);
    }
}
