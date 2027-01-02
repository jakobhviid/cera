//! **The one list** (DESIGN.md, "What Go To is for, and its rules", "One list, everywhere"; the maintainer,
//! 2026-12-28: "it should be one list across all of them, and one can lead to the other if the task requires it").
//! Go To is the same list in the Mail window, a viewer, the Calendar and the Contacts window: the same things (places,
//! people, events, calendars, commands, settings), and for each kind of thing the same actions, with the same titles
//! in the same order, whichever window it is opened in, so the hand learns one list. What is in view (an open message,
//! the event or the contact selected) changes which of its actions are offered and puts them first ([`list`],
//! [`context_first`]); everything else stays offered after, ranked as ever.
//!
//! Things lead to each other through Go To's own levels, never a hidden key: a message's sender is a person row
//! ("›") that opens the person's actions in place, an event's organiser and attendees the same, and a person's
//! Events ("›") the events with them, each opening its own actions. Escape goes back.
//!
//! The windows gather what they hold (`Parts`) and draw what this gives; the popovers, menus and hover buttons take
//! their actions and order from the same functions ([`person_actions`], [`event_actions`], [`MESSAGE_ACTIONS`]), so
//! an action has one title and one place in the order wherever it is offered. A key is shown only where it does
//! exactly that row: the windows' keys differ (Ctrl+D stars mail and duplicates an event), so an action's key shows
//! in the window whose key it is, on the thing in view there ([`keyed`]).
//!
//! **The test** for every row: from what is on the screen, can the person tell exactly what Enter will do, without
//! remembering anything done earlier in the list?

use quickpick::Hit;

pub mod people;

use crate::commands::{self, Platform};
use crate::goto::{Row, RowKind};

/// The window Go To is opened in. It decides only which window's own commands are offered and which keys show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    Mail,
    /// A message in a window of its own: Mail's list, without what needs a list (`commands::VIEWER_COMMANDS`).
    Viewer,
    Calendar,
    Contacts,
    /// Go To in a window of its own, opened from outside Cera's windows (the desktop's global key, `cera --go-to`):
    /// nothing is in view, no window's own commands are offered, every app command is (none is the window it is in),
    /// and no key shows, since no window's key works there.
    Outside,
}

// People ---------------------------------------------------------------------------------------------------------

/// A person's row, from every window: their name (or address), the address under it (with the account's label when
/// several are open), and "›": Enter opens their actions (rule 3). One row per address, so the right one of three
/// Peters (or of Peter's two addresses) is picked. Its ID is `person:` and the address; a contact's card without an
/// address is `contact:` and the card's key.
pub fn person_row(name: &str, address: Option<&str>, card: Option<&str>, whose: Option<&str>) -> Row {
    let address = address.map(str::trim).filter(|address| !address.is_empty());
    let title = match (name.trim(), address) {
        ("", Some(address)) => address,
        ("", None) => "No Name",
        (name, _) => name,
    };
    let id = match (address, card) {
        (Some(address), _) => format!("person:{address}"),
        (None, Some(card)) => format!("contact:{card}"),
        (None, None) => "person:".to_owned(),
    };
    let detail = match (address, whose) {
        (Some(address), Some(whose)) => Some(format!("{address} · {whose}")),
        (Some(address), None) => Some(address.to_owned()),
        (None, whose) => whose.map(str::to_owned),
    };
    Row::new(id, RowKind::Person, title).detail(detail).aliases(address.map(str::to_owned)).opens()
}

/// What a person's row says of their work, before the address on its second line, so two people of the same name are
/// told apart (maintainer, 2026-12-29): the job title and the organisation from their card, "Designer · Acme, Sales";
/// none where the card has neither. The same facts as the person card's, in one line.
pub fn person_work(title: Option<&str>, organization: Option<&str>) -> Option<String> {
    let said: Vec<&str> = [title, organization].into_iter().flatten().map(str::trim).filter(|text| !text.is_empty()).collect();
    (!said.is_empty()).then(|| said.join(" · "))
}

/// The contacts an address can be added to (Add to Existing Contact…, a list on Go To's engine: DESIGN.md, "What Go To
/// is for, and its rules"): one row per contact, by name, the contact's name with its addresses on the second line (and
/// the account's label when several are open), so two Annas are told apart by the addresses they have. Its ID is
/// `into:` and the contact's key; Enter opens that contact's form with the address added. A contact with no name is
/// called by its first address, and one with neither "No Name". Read from the store's list, never asked of Proton.
pub fn existing_contact_rows(entries: &[crate::contacts::Entry]) -> Vec<Row> {
    let mut rows: Vec<(String, Row)> = entries
        .iter()
        .map(|entry| {
            let name = entry.name.trim();
            let title = match (name, entry.emails.first()) {
                ("", Some(first)) => first.as_str(),
                ("", None) => "No Name",
                (name, _) => name,
            };
            let addresses = (!entry.emails.is_empty()).then(|| entry.emails.join(", "));
            let detail = match (addresses, entry.whose.as_deref()) {
                (Some(addresses), Some(whose)) => Some(format!("{addresses} · {whose}")),
                (Some(addresses), None) => Some(addresses),
                (None, Some(whose)) => Some(format!("No address · {whose}")),
                (None, None) => Some("No address".to_owned()),
            };
            (title.to_lowercase(), Row::new(format!("into:{}", entry.key()), RowKind::Person, title).detail(detail))
        })
        .collect();
    rows.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.id.cmp(&right.1.id)));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// The key of the contact an `into:` row (Add to Existing Contact…) is for.
pub fn existing_contact_key(id: &str) -> Option<&str> {
    id.strip_prefix("into:").filter(|key| !key.is_empty())
}

/// The address of a `person:` row's ID.
pub fn person_address(id: &str) -> Option<&str> {
    id.strip_prefix("person:").filter(|address| !address.is_empty())
}

/// What a person's actions are decided over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PersonFacts {
    /// They have an address (a card can have none): what is done by mail and by invitation needs one.
    pub has_address: bool,
    /// They are a contact of an open account: their card can be shown and edited; else one can be made.
    pub in_contacts: bool,
    /// How many events with them Go To found (as organiser or attendee): Events "›" lists them.
    pub events: usize,
}

/// **A person's actions, the same in every window** (rule 3): Show Mail, New Message, then Show Contact and Edit
/// Contact for a contact, or Add to Contacts… for one who is not (a new card filled with their name and address, so it
/// asks for more), New Event With… (the Calendar's form with them invited), Events "›" where events with them were
/// found, then Copy Address. Without an address only the card's rows. Their IDs are `act:` and the action's name; no
/// key of their own ([`keyed`] adds the window's where it does exactly the row).
pub fn person_actions(facts: PersonFacts) -> Vec<Row> {
    let mut rows = Vec::new();
    if facts.has_address {
        rows.push(Row::new("act:show-mail", RowKind::Command, "Show Mail").aliases(["messages", "conversations", "their mail"]));
        rows.push(Row::new("act:new-message", RowKind::Command, "New Message").aliases(["write to", "compose", "email to"]));
    }
    if facts.in_contacts {
        rows.push(Row::new("act:show-contact", RowKind::Command, "Show Contact").aliases(["card", "details", "address book"]));
        rows.push(Row::new("act:edit-contact", RowKind::Command, "Edit Contact").aliases(["change", "modify", "edit card"]));
    } else if facts.has_address {
        rows.push(Row::new("act:add-contact", RowKind::Command, "Add to Contacts…").aliases(["save contact", "new contact", "address book"]));
        rows.push(
            Row::new("act:add-existing-contact", RowKind::Command, "Add to Existing Contact…")
                .aliases(["existing contact", "another address", "second address", "join contact"])
                .opens(),
        );
    }
    if facts.has_address {
        rows.push(Row::new("act:new-event-with", RowKind::Command, "New Event With…").aliases(["meeting", "invite", "calendar"]));
    }
    if facts.events > 0 {
        let found = if facts.events == 1 { "1 event".to_owned() } else { format!("{} events", facts.events) };
        rows.push(
            Row::new("act:events-with", RowKind::Command, "Events")
                .detail(Some(found))
                .aliases(["calendar", "meetings", "upcoming", "agenda"])
                .opens(),
        );
    }
    if facts.has_address {
        rows.push(Row::new("act:copy-address", RowKind::Command, "Copy Address").aliases(["clipboard"]));
    }
    rows
}

// Events ---------------------------------------------------------------------------------------------------------

/// What an event's actions are decided over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventFacts {
    /// It has a meeting link.
    pub link: bool,
    /// The person was invited to it, with their answer so far; `None` when they were not.
    pub invited: Option<Option<crate::invitations::Answer>>,
    /// It was cancelled by its organizer: nothing is answered.
    pub cancelled: bool,
    /// The person can change it (its calendar is theirs to write to), so it can be duplicated.
    pub can_change: bool,
    /// The person was invited to it, did not organise it, and its calendar is theirs to write to: Remove from
    /// Calendar… takes it off (the web calendar lets an invitee delete their own copy). Never with `can_change`.
    pub can_remove: bool,
    /// It invites someone besides the person (an organiser or attendees), whom Email Attendees… writes to.
    pub attendees: bool,
    /// Its notes name the message it was made from (`cera_core::calendar::named_message`), which Show Message opens.
    pub from_message: bool,
}

/// **An event's actions, the same in every window** (rule 3): Open, which shows it in the Calendar window with its
/// popover; Join Meeting when it has a link; for an invitation, Accept, Maybe and Decline, each but the answer given
/// (rule 10: Enter on it would do nothing), and Show Invitation in Mail; Show Message for one made from a message;
/// Email Attendees… where it invites anyone (a composer to them all, the title as its subject); Duplicate where the
/// calendar takes a copy. The people on it follow ([`event_people`]). Their IDs are `act:` and the action's name.
pub fn event_actions(facts: EventFacts) -> Vec<Row> {
    use crate::invitations::Answer;
    let mut rows = vec![Row::new("act:open-event", RowKind::Command, "Open").aliases(["view", "details", "see"])];
    if facts.link {
        rows.push(Row::new("act:join", RowKind::Command, "Join Meeting").aliases(["call", "video", "meet", "zoom"]));
    }
    if let Some(given) = facts.invited {
        if !facts.cancelled {
            for (answer, id, title, aliases) in [
                (Answer::Yes, "act:accept", "Accept", ["yes", "going", "attend"]),
                (Answer::Maybe, "act:maybe", "Maybe", ["tentative", "perhaps", "might"]),
                (Answer::No, "act:decline", "Decline", ["no", "not going", "reject"]),
            ] {
                if given != Some(answer) {
                    rows.push(Row::new(id, RowKind::Command, title).aliases(aliases));
                }
            }
        }
        rows.push(Row::new("act:show-invitation", RowKind::Command, "Show Invitation in Mail").aliases(["message", "mail", "invite"]));
    }
    if facts.from_message {
        rows.push(Row::new("act:show-message", RowKind::Command, "Show Message").aliases(["mail", "source", "original mail"]));
    }
    if facts.attendees {
        rows.push(Row::new("act:email-attendees", RowKind::Command, "Email Attendees…").aliases(["write", "mail", "invitees"]));
    }
    // Rule 10: left out where the calendar cannot take a copy (a subscribed or a read-only one).
    if facts.can_change {
        rows.push(Row::new("act:duplicate", RowKind::Command, "Duplicate").aliases(["copy", "copy of", "again"]));
    }
    rows
}

/// An event's right click, in groups (each a menu section), by the menus' rule (maintainer, 2026-12-29): the one
/// list's actions ([`event_actions`]) with the window's Edit…, Copy and Delete. Open and Join Meeting first; then
/// Edit…, Duplicate and Copy where the calendar takes them (Copy always: what is copied is pasted elsewhere); an
/// invitation's answers, each but the one given; the mail about it (Show Invitation in Mail, Show Message, Email
/// Attendees…); Delete last in a group of its own, "Delete…" where it asks which occurrences first (`asks_first`: the
/// event repeats and has no one invited), as the popover's; for an invitation the person may take off their calendar,
/// Remove from Calendar takes its place, alone at the end (`act:remove`: at once, its organiser's word waiting for
/// Undo where they are told). Each entry is its ID (the one list's `act:` IDs, and `act:edit`, `act:copy`,
/// `act:delete`) and its title.
pub fn event_menu(facts: EventFacts, asks_first: bool) -> Vec<Vec<(String, String)>> {
    const GROUPS: &[&[&str]] = &[
        &["act:open-event", "act:join"],
        &["act:edit", "act:duplicate", "act:copy"],
        &["act:accept", "act:maybe", "act:decline"],
        &["act:show-invitation", "act:show-message", "act:email-attendees"],
        &["act:delete", "act:remove"],
    ];
    let mut entries: Vec<(String, String)> = event_actions(facts).into_iter().map(|row| (row.id, row.title)).collect();
    if facts.can_change {
        entries.push(("act:edit".to_owned(), "Edit…".to_owned()));
        entries.push(("act:delete".to_owned(), if asks_first { "Delete…" } else { "Delete" }.to_owned()));
    }
    if facts.can_remove && !facts.can_change {
        entries.push(("act:remove".to_owned(), "Remove from Calendar".to_owned()));
    }
    entries.push(("act:copy".to_owned(), "Copy".to_owned()));
    GROUPS
        .iter()
        .map(|group| group.iter().filter_map(|id| entries.iter().find(|(known, _)| known == id).cloned()).collect::<Vec<_>>())
        .filter(|group| !group.is_empty())
        .collect()
}

/// The key beside an event's menu entry `id` ([`event_menu`]'s IDs), on `platform`: the Calendar window's key that
/// does exactly the entry on the event the menu is open on, which opening the menu selects ("Across the flow" C of
/// the events flow review: every menu shows its items' keys, as GNOME's and the Mac's menus do). Open is Return; Join
/// Meeting, Edit…, Duplicate, Copy and Delete the window's table's; the answers and Remove from Calendar have none (the
/// Delete key on an invitation does not remove it). On GNOME it is an accelerator ("<Control>d") for the menu model's
/// `accel` attribute, on the Mac the symbols.
pub fn event_menu_key(id: &str, platform: Platform) -> Option<String> {
    let command = match id {
        "act:open-event" => {
            return Some(match platform {
                Platform::Linux => "Return",
                Platform::Mac => "↩",
            }
            .to_owned());
        }
        "act:join" => "join-meeting",
        "act:edit" => "edit-event",
        "act:duplicate" => "duplicate-event",
        "act:copy" => "copy-event",
        "act:delete" => "delete-event",
        _ => return None,
    };
    key_in(Here::Calendar, command, platform)
}

/// How many of an event's people get a row: a list shows about seven (rule 3), and Email Attendees… writes to all.
pub const PEOPLE_SHOWN: usize = 5;

/// Email Attendees… as the Mac names it: an event's people are its "Invitees" there, as Calendar.app names them
/// (DESIGN.md, "Words"), where GNOME's are "Attendees", as GNOME Calendar's.
pub const EMAIL_INVITEES: &str = "Email Invitees…";

/// An event's rows ([`event_actions`], [`event_people`]) and menu titles in the Mac's words: Email Attendees… as
/// Email Invitees…, an attendee's part as "Invitee". Everything else as it is.
#[must_use]
pub fn mac_title(title: &str) -> String {
    if title == "Email Attendees…" { EMAIL_INVITEES.to_owned() } else { title.to_owned() }
}

/// [`mac_title`] over rows, and an attendee's second line ("Attendee · ann@example.org") as "Invitee · …".
#[must_use]
pub fn in_mac_words(rows: Vec<Row>) -> Vec<Row> {
    rows.into_iter()
        .map(|mut row| {
            row.title = mac_title(&row.title);
            if let Some(rest) = row.detail.as_deref().and_then(|detail| detail.strip_prefix("Attendee · ")) {
                row.detail = Some(format!("Invitee · {rest}"));
            }
            row
        })
        .collect()
}

/// The people on an event, after its actions: the organiser, then the attendees (`(name, address)`), at most
/// [`PEOPLE_SHOWN`], each a person row whose second line says their part ("Organiser · anna@example.org") and whose
/// Enter opens their actions in place. `own` are the account's addresses, left out.
pub fn event_people(organiser: Option<(&str, &str)>, attendees: &[(&str, &str)], own: &[String]) -> Vec<Row> {
    let mine = |address: &str| own.iter().any(|own| own.eq_ignore_ascii_case(address.trim()));
    let mut seen: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    let parts = organiser.map(|person| ("Organiser", person)).into_iter().chain(attendees.iter().map(|person| ("Attendee", *person)));
    for (part, (name, address)) in parts {
        let folded = address.trim().to_lowercase();
        if folded.is_empty() || mine(address) || seen.contains(&folded) {
            continue;
        }
        seen.push(folded);
        let row = person_row(name, Some(address), None, None);
        rows.push(row.detail(Some(format!("{part} · {}", address.trim()))));
        if rows.len() == PEOPLE_SHOWN {
            break;
        }
    }
    rows
}

// Messages -------------------------------------------------------------------------------------------------------

/// **A message's actions, in the one order** every menu offers them in (Go To with the message in view, the
/// conversation's menu, a row's context menu): groups, each a menu section, ordered for a menu (maintainer,
/// 2026-12-29). A menu opens at the pointer, so its top costs least: what is done most goes first, and what destroys
/// goes last in a group of its own. Move to Spam goes with the sender's actions ("I do not want this sender"); Archive
/// and Move to Trash, the two ways of "done with this", end it, and Delete Forever… comes after them where it applies.
/// The reading header and the hover buttons are toolbars, read left to right, and keep their own order
/// (`crate::hover`). The names are the commands' (`crate::commands`).
pub const MESSAGE_ACTIONS: &[&[&str]] = &[
    &["open-in-window"],
    &["reply", "reply-all", "forward", "forward-as-attachment"],
    &["mark-read", "mark-unread", "star", "unstar"],
    &["move-to", "label-as", "snooze", "unsnooze"],
    &["new-event-from-message"],
    &["show-headers", "show-original", "save-as-file", "print", "light-or-dark"],
    &["spam", "not-spam", "block-sender", "report-phishing", "unsubscribe"],
    &["archive", "trash"],
    &["delete-forever"],
];

/// Whether the command `name` is one of a message's actions.
pub fn is_message_action(name: &str) -> bool {
    MESSAGE_ACTIONS.iter().any(|group| group.contains(&name))
}

/// The message's actions in Go To as `context` stands (the rows selected, the message shown), in
/// [`MESSAGE_ACTIONS`]'s order: only those that apply (rule 10), each with its key (rule 2), a verb with an opposite as
/// the way that applies (rule 5). None with nothing selected.
pub fn message_actions(platform: Platform, context: &commands::Context) -> Vec<Row> {
    if context.selected == 0 {
        return Vec::new();
    }
    MESSAGE_ACTIONS
        .iter()
        .flat_map(|group| group.iter())
        .filter_map(|name| commands::definition(name))
        .filter(|definition| (!context.viewer || commands::in_viewer(definition.name)) && (definition.applies)(context))
        .map(|definition| definition.row(platform, context))
        .collect()
}

/// How many links of one message Go To lists: a newsletter has dozens, and a list that long is not a list to choose from
/// (the first ones are the ones that matter; a link beyond them is reached with the pointer).
const LINKS_LISTED: usize = 10;

/// The row id's kind for a link; the rest of the id is the message's id, a colon and the address.
pub const LINK_ROW: &str = "link";
/// The row id's kinds for an attachment's Open and Save; the rest of the id is the message's id, a colon and the file's.
pub const FILE_OPEN_ROW: &str = "file-open";
pub const FILE_SAVE_ROW: &str = "file-save";

/// What a link says of where it goes, for its row: the site without `www.`, and its path where another link of the
/// message goes to the same site, so two rows are never alike ("example.com", "example.com/unsubscribe"). None for an
/// address that is not a web page (Go To lists only those).
fn link_site(href: &str) -> Option<(String, String)> {
    let url = url::Url::parse(href.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_start_matches("www.").to_owned();
    let path = url.path().trim_end_matches('/');
    let path: String = path.chars().take(32).collect();
    Some((host, path))
}

/// The rows for what a message holds besides its text, in Go To after the message's actions: for each attachment
/// "Open Report.pdf" and "Save Report.pdf…" (a file chooser asks where), for each link "Open Link example.com", each
/// with a plain Enter and nothing hidden (rule 1). A row whose Enter asks first says so with "…": "Open Setup.exe…"
/// for a file whose name says it is a program or a web page (`files::named_risk`), "Open Link… example.com" for a link
/// that `asks` says will ask (`links::asks`: a warning, a suspect message, or Ask Before Opening Links on Always).
/// `files` are the attachments' ids and names, `links` the addresses in the body in order, `message` the message they
/// are of; a link twice, or to a site that has no page address, is listed once or not at all.
pub fn thing_rows(message: u64, files: &[(u64, String)], links: &[String], asks: impl Fn(&str) -> bool) -> Vec<Row> {
    let mut rows = Vec::new();
    for (id, name) in files {
        let open = if crate::files::named_risk(name).is_some() { format!("Open {name}…") } else { format!("Open {name}") };
        rows.push(Row::new(format!("{FILE_OPEN_ROW}:{message}:{id}"), RowKind::Command, open).aliases(["attachment", "file"]));
        rows.push(Row::new(format!("{FILE_SAVE_ROW}:{message}:{id}"), RowKind::Command, format!("Save {name}…")).aliases(["attachment", "file", "download"]));
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut sites: Vec<(&str, String, String)> = Vec::new();
    for href in links {
        if seen.contains(&href.as_str()) {
            continue;
        }
        seen.push(href);
        if let Some((host, path)) = link_site(href) {
            sites.push((href, host, path));
        }
    }
    // A site with one link is named alone; a site with several, each by its path too, so no two rows read alike.
    let mut titles: Vec<String> = Vec::new();
    for (href, host, path) in &sites {
        if titles.len() >= LINKS_LISTED {
            break;
        }
        let several = sites.iter().filter(|(_, other, _)| other == host).count() > 1;
        let verb = if asks(href) { "Open Link…" } else { "Open Link" };
        let title = if several { format!("{verb} {host}{path}") } else { format!("{verb} {host}") };
        // The same words twice would be two rows with one answer (the same page with another query): the first stays.
        if titles.contains(&title) {
            continue;
        }
        titles.push(title.clone());
        rows.push(Row::new(format!("{LINK_ROW}:{message}:{href}"), RowKind::Command, title).detail(Some((*href).to_owned())).aliases(["url", "website"]));
    }
    rows
}

/// The sender of the message in view, as a person row after its actions: "Anna Berg", "From · anna@example.org", and
/// "›": Enter opens their actions in place.
pub fn sender_row(name: &str, address: &str) -> Option<Row> {
    let address = address.trim();
    if address.is_empty() {
        return None;
    }
    Some(person_row(name, Some(address), None, None).detail(Some(format!("From · {address}"))))
}

/// The people a message in view went to, as person rows after its sender: "John Smith", "To · john@example.org", and
/// "›", Enter opening their actions in place (what a person's popover in the head offers, by the keyboard). Each once,
/// at most [`PEOPLE_SHOWN`], the account's own addresses (`own`) and the sender left out. `people` are `(name, address)`.
pub fn recipient_rows(people: &[(&str, &str)], sender: &str, own: &[String]) -> Vec<Row> {
    let mut seen: Vec<String> = vec![sender.trim().to_lowercase()];
    let mut rows = Vec::new();
    for (name, address) in people {
        let folded = address.trim().to_lowercase();
        if folded.is_empty() || seen.contains(&folded) || own.iter().any(|own| own.eq_ignore_ascii_case(address.trim())) {
            continue;
        }
        seen.push(folded);
        rows.push(person_row(name, Some(address), None, None).detail(Some(format!("To · {}", address.trim()))));
        if rows.len() == PEOPLE_SHOWN {
            break;
        }
    }
    rows
}

/// The row id's kind for what a message's body offers besides its links and files; the rest of the id is the message's
/// id, a colon and the [`BodyAct`]'s key.
pub const BODY_ROW: &str = "body";

/// What a message's body offers in Go To besides its files and links (DESIGN.md, "Moving between the areas"): what its
/// notices' and its own buttons do, so none of them needs the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyAct {
    LoadRemote,
    ShowPictures,
    ShowQuote,
    HideQuote,
    /// The body could not be read; open it again.
    TryAgain,
    Accept,
    Maybe,
    Decline,
    /// The shield's popover: the trackers blocked and the links cleaned (`privacy`).
    Trackers,
}

impl BodyAct {
    const ALL: [BodyAct; 9] = [
        BodyAct::LoadRemote,
        BodyAct::ShowPictures,
        BodyAct::ShowQuote,
        BodyAct::HideQuote,
        BodyAct::TryAgain,
        BodyAct::Accept,
        BodyAct::Maybe,
        BodyAct::Decline,
        BodyAct::Trackers,
    ];

    /// Its row's words, each saying what Enter does (rule 1).
    pub fn title(self) -> &'static str {
        match self {
            BodyAct::LoadRemote => "Load Remote Content",
            BodyAct::ShowPictures => "Show Pictures in the Message",
            BodyAct::ShowQuote => "Show Quoted Text",
            BodyAct::HideQuote => "Hide Quoted Text",
            BodyAct::TryAgain => "Open the Message Again",
            BodyAct::Accept => "Accept Invitation",
            BodyAct::Maybe => "Answer Maybe to Invitation",
            BodyAct::Decline => "Decline Invitation",
            BodyAct::Trackers => "Show Trackers and Cleaned Links",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            BodyAct::LoadRemote => "load-remote",
            BodyAct::ShowPictures => "show-pictures",
            BodyAct::ShowQuote => "show-quote",
            BodyAct::HideQuote => "hide-quote",
            BodyAct::TryAgain => "try-again",
            BodyAct::Accept => "accept",
            BodyAct::Maybe => "maybe",
            BodyAct::Decline => "decline",
            BodyAct::Trackers => "trackers",
        }
    }

    pub fn parse(key: &str) -> Option<BodyAct> {
        BodyAct::ALL.into_iter().find(|act| act.key() == key)
    }

    fn aliases(self) -> &'static [&'static str] {
        match self {
            BodyAct::LoadRemote => &["images", "pictures", "remote images", "blocked"],
            BodyAct::ShowPictures => &["images", "embedded", "inline"],
            BodyAct::ShowQuote | BodyAct::HideQuote => &["quote", "earlier messages", "history"],
            BodyAct::TryAgain => &["retry", "reload"],
            BodyAct::Accept => &["yes", "going", "attend"],
            BodyAct::Maybe => &["tentative", "perhaps"],
            BodyAct::Decline => &["no", "not going"],
            BodyAct::Trackers => &["privacy", "shield", "tracking", "tracker protection"],
        }
    }
}

/// The rows of what message `message`'s body offers now (`acts`, in the order given), after its files and links.
pub fn body_rows(message: u64, acts: &[BodyAct]) -> Vec<Row> {
    acts.iter()
        .map(|act| Row::new(format!("{BODY_ROW}:{message}:{}", act.key()), RowKind::Command, act.title()).aliases(act.aliases().iter().copied()))
        .collect()
}

/// The [`BodyAct`] and message of a [`BODY_ROW`] row's id, after its kind.
pub fn body_pick(rest: &str) -> Option<(u64, BodyAct)> {
    let (message, act) = rest.split_once(':')?;
    Some((message.parse().ok()?, BodyAct::parse(act)?))
}

// The app's commands ---------------------------------------------------------------------------------------------

/// The commands that are the app's, not one window's: offered the same in every window, in this order, with these
/// titles; each acts through the application (the window it needs comes forward).
pub const APP_COMMANDS: &[(&str, &str, &[&str])] = &[
    ("new-message", "New Message", &["write to", "compose", "email to"]),
    ("new-event", "New Event", &["add event", "create event", "meeting", "appointment"]),
    ("new-contact", "New Contact", &["add contact", "create contact", "add person"]),
    ("mail-window", "Go to Mail", &["mail", "inbox", "switch"]),
    ("calendar-window", "Go to Calendar", &["calendar", "agenda", "switch"]),
    ("contacts-window", "Go to Contacts", &["contacts", "address book", "people", "switch"]),
    ("refresh", "Refresh", &["reload", "sync", "fetch or check for new mail"]),
    ("preferences", "Preferences…", &["settings", "options"]),
];

/// Whether the command `name` is the app's ([`APP_COMMANDS`]).
pub fn is_app_command(name: &str) -> bool {
    APP_COMMANDS.iter().any(|(known, _, _)| *known == name)
}

/// The window's key for its command `name`, where its table has the command and a key for it.
pub fn key_in(here: Here, name: &str, platform: Platform) -> Option<String> {
    match here {
        Here::Mail | Here::Viewer => commands::definition(name).and_then(|definition| definition.key(platform)),
        Here::Calendar => crate::calendar_commands::definition(name).and_then(|definition| definition.key(platform)),
        Here::Contacts => crate::contacts_commands::definition(name).and_then(|definition| definition.key(platform)),
        Here::Outside => None,
    }
}

/// The app's commands as Go To offers them in `here`: every one but going to the window it is in, each with the
/// window's key where its table has one (Ctrl+N is New Message in Mail, New Event in the Calendar). Their IDs are
/// `cmd:` and the name.
pub fn app_rows(here: Here, platform: Platform) -> Vec<Row> {
    let own = match here {
        Here::Mail | Here::Viewer => "mail-window",
        Here::Calendar => "calendar-window",
        Here::Contacts => "contacts-window",
        Here::Outside => "",
    };
    APP_COMMANDS
        .iter()
        .filter(|(name, _, _)| *name != own)
        .map(|(name, title, aliases)| {
            // The Mac's name for Preferences (docs/design/mac.md, "Settings").
            let title = if platform == Platform::Mac && *name == "preferences" { "Settings…" } else { title };
            Row::new(format!("cmd:{name}"), RowKind::Command, title).aliases(aliases.iter().copied()).key(key_in(here, name, platform))
        })
        .collect()
}

// What a row opens ------------------------------------------------------------------------------------------------

/// What Enter on a row needs on the screen (DESIGN.md, "Go To from anywhere"): only that, never the other windows.
/// The Mail window is shown only for what is done in it (a place, a search, a person's mail); a composer, a viewer
/// and Preferences open alone, the Mail window behind them made hidden if it was not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// A list in Go To's place (a person's or an event's actions, Events "›").
    InPlace,
    /// A composer alone.
    Composer,
    /// A message in a viewer window of its own (from outside Cera's windows; from a window, the Mail window shows it).
    Viewer,
    Mail,
    Calendar,
    Contacts,
    /// Preferences alone.
    Preferences,
    /// Nothing more on the screen (an answer to an invitation, the address copied, a meeting's link in the browser).
    Nothing,
}

/// What Enter on the row `id` needs, from `here`: the rows every window shares, a person's actions and an event's.
pub fn needs(here: Here, id: &str) -> Needs {
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    match (kind, rest) {
        ("person" | "contact" | "event", _) | ("act", "events-with" | "add-existing-contact") => Needs::InPlace,
        ("cmd", "new-message") | ("act", "new-message" | "email-attendees") => Needs::Composer,
        ("cmd", "new-event") | ("cmd", "calendar-window") | ("act", "new-event-with" | "open-event" | "duplicate") => Needs::Calendar,
        ("cmd", "new-contact") | ("cmd", "contacts-window") | ("act", "show-contact" | "edit-contact" | "add-contact") | ("into", _) => Needs::Contacts,
        ("cmd", "preferences") | ("set", _) => Needs::Preferences,
        ("act", "show-message" | "show-invitation") if here == Here::Outside => Needs::Viewer,
        ("cmd", "mail-window") | ("place" | "search", _) | ("act", "show-mail" | "show-message" | "show-invitation") => Needs::Mail,
        (calendar, _) if calendar.starts_with("calendar-") => Needs::Calendar,
        _ => Needs::Nothing,
    }
}

impl From<Needs> for cera_wire::messages::Needs {
    /// What the app is told of a row's needs: a composer opens alone; everything else is shown in the window it is
    /// done in (the apps are separate processes on the Mac, each with the one window its route names).
    fn from(needs: Needs) -> Self {
        match needs {
            Needs::Composer => Self::Composer,
            _ => Self::Window,
        }
    }
}

// Keys and the thing in view -------------------------------------------------------------------------------------

/// The window commands that do one of a thing's actions on the thing selected there: the action's row takes the
/// command's key in that window, and the command's own row gives way to it while the thing is in view.
const SAME_AS: &[(Here, &str, &str)] = &[
    (Here::Calendar, "act:duplicate", "duplicate-event"),
    (Here::Calendar, "act:join", "join-meeting"),
    (Here::Calendar, "act:accept", "accept-invitation"),
    (Here::Calendar, "act:maybe", "maybe-invitation"),
    (Here::Calendar, "act:decline", "decline-invitation"),
    (Here::Calendar, "act:show-invitation", "show-invitation"),
    (Here::Contacts, "act:edit-contact", "edit-contact"),
    (Here::Contacts, "act:new-message", "new-message-to"),
    (Here::Contacts, "act:show-mail", "show-mail-with"),
    (Here::Contacts, "act:new-event-with", "new-event-with"),
    (Here::Contacts, "act:copy-address", "copy-address"),
];

/// `rows`, a thing's actions, with `here`'s keys where a key there does exactly the row: the thing is the one in view
/// there (selected), on which the window's command acts.
pub fn keyed(rows: Vec<Row>, here: Here, platform: Platform) -> Vec<Row> {
    rows.into_iter()
        .map(|row| {
            let key = SAME_AS.iter().find(|(at, act, _)| *at == here && *act == row.id).and_then(|(_, _, name)| key_in(here, name, platform));
            match key {
                Some(key) => row.key(Some(key)),
                None => row,
            }
        })
        .collect()
}

/// The thing in view's rows at Go To's top level: its actions (`rows`, from [`person_actions`], [`event_actions`] or
/// [`message_actions`], [`keyed`] for the window) and the things it leads to (a sender, an organiser), marked
/// [`Row::in_view`]; an action's second line names the thing (`about`: "Lunch", "Anna Berg") where it says nothing
/// else, so "Duplicate" says which event. Its title stays the action's, as in the thing's own list.
pub fn in_view(rows: Vec<Row>, about: Option<&str>) -> Vec<Row> {
    rows.into_iter()
        .map(|row| {
            let row = match (about, &row.detail) {
                (Some(about), None) if row.kind == RowKind::Command => row.detail(Some(about.to_owned())),
                _ => row,
            };
            row.in_view()
        })
        .collect()
}

/// What a window gathers for Go To's top level, each part as the window holds it (rule 7: as the list opens).
#[derive(Clone, Debug, Default)]
pub struct Parts {
    /// The thing in view's rows ([`in_view`]).
    pub in_view: Vec<Row>,
    /// The mailboxes, folders and labels ("Go to Inbox").
    pub places: Vec<Row>,
    /// With rows selected in Mail, where they can go and the labels they can take ("Move to Receipts").
    pub verbs: Vec<Row>,
    /// Everyone known: the contacts of every open account and the senders who are none ([`person_row`]).
    pub people: Vec<Row>,
    /// The events found by title (`goto::event_row`).
    pub events: Vec<Row>,
    /// The calendars, shown or hidden (`goto::calendar_rows`).
    pub calendars: Vec<Row>,
    /// The window's own commands (`commands::rows`, `calendar_commands::rows`, `contacts_commands::rows`).
    pub commands: Vec<Row>,
    /// The settings, found by name.
    pub settings: Vec<Row>,
}

/// **Go To's top level, the same in every window**: the thing in view's rows first, then the places, the selection's
/// verbs, the people, the events, the calendars, the window's own commands, the app's commands ([`app_rows`]) and the
/// settings. A window command whose action the thing in view offers gives way to it ([`SAME_AS`]), as do the app's
/// commands in a window's table, so each shows once, with the app's title and place; a row's ID shows once, the first
/// kept.
pub fn list(here: Here, platform: Platform, parts: Parts) -> Vec<Row> {
    let Parts { in_view, places, verbs, people, events, calendars, commands, settings } = parts;
    let replaced: Vec<String> = SAME_AS
        .iter()
        .filter(|(at, act, _)| *at == here && in_view.iter().any(|row| row.id == *act))
        .map(|(_, _, name)| format!("cmd:{name}"))
        .collect();
    let commands = commands.into_iter().filter(|row| {
        let name = row.id.strip_prefix("cmd:").unwrap_or_default();
        !is_app_command(name) && !replaced.contains(&row.id)
    });
    let mut seen = std::collections::HashSet::new();
    in_view
        .into_iter()
        .chain(places)
        .chain(verbs)
        .chain(people)
        .chain(events)
        .chain(calendars)
        .chain(commands)
        .chain(app_rows(here, platform))
        .chain(settings)
        .filter(|row| seen.insert(row.id.clone()))
        .collect()
}

/// What shows before anything is typed at Go To's top level, in every window: the rows used most lately, of any kind,
/// then in the list's order (the places first on a first run), at most [`people::BEFORE_MOST`]; the thing in view's
/// few come before them.
pub const BEFORE: crate::goto::order::Before = crate::goto::order::Before::With(people::BEFORE_KINDS, people::BEFORE_MOST);

/// **Go To's top level in `here`**, from what the window gathered (`parts`): the one list ([`list`]), the search row
/// last with the search field's key, and what shows first ([`BEFORE`]).
pub fn top(here: Here, platform: Platform, parts: Parts) -> crate::goto::order::List {
    let mut level = crate::goto::order::List::new(people::top_words(), list(here, platform, parts));
    level.before = BEFORE;
    level.search = Some(key_in(here, "search-messages", platform));
    level
}

/// **An event's actions as a level** (rule 3), the event at the top (its title, its time and calendar): its actions
/// ([`event_actions`]) and then the people on it ([`event_people`]), from every window.
pub fn event_level(title: &str, when: &str, calendar: &str, facts: EventFacts, people: Vec<Row>) -> crate::goto::order::List {
    let mut rows = event_actions(facts);
    rows.extend(people);
    let words = people::LevelWords {
        title: title.to_owned(),
        placeholder: format!("Actions for {title}"),
        header: Some((title.to_owned(), format!("{when} · {calendar}"))),
    };
    crate::goto::order::List::new(words, rows)
}

/// How many of the thing in view's rows show before anything is typed, ahead of what shows there otherwise.
pub const IN_VIEW_FIRST: usize = 5;

/// A hit's coarse tier (`quickpick::Tier`, two steps of [`quickpick::Tier::rank`] each): 0 an exact match of the title or
/// an alias, 1 the start of the title (or its initials) or of an alias, 2 the start of a word, 3 inside a word, 4
/// scattered letters; an entry ranked lower ([`quickpick::Entry::rank_offset`]) a coarse tier lower each.
fn coarse_tier(hit: &Hit) -> u16 {
    let rank = hit.matched.as_ref().map_or(0, |matched| u16::from(matched.tier.rank())) + 2 * u16::from(hit.entry.rank_offset);
    rank / 2
}

/// `hits`, ranked as Go To ranks them, with the rows about the thing in view (`in_view` says which IDs) lifted **one
/// coarse tier** (DESIGN.md, "What Go To is for, and its rules", "What is in view comes first"; maintainer,
/// 2026-12-29), so "unread" in a message gives Mark as Unread above the Unread Count setting:
///
/// 1. A row learned for the text ([`Hit::learned`]) stays first.
/// 2. Then by coarse tier ([`coarse_tier`]); a row about the thing in view counts one coarse tier better, but never
///    rises into the exact tier, so it is never above an exact match of another row.
/// 3. Within a coarse tier the thing in view's rows come first; among them, and among the rest, the ranker's order
///    holds (the title before an alias, then frecency, the finer score, the kind, the title). In the exact tier the
///    title's exact match stays above an alias's: there only an equal match puts the thing in view first.
///
/// A stable re-sort of the ranker's order, so `quickpick` stays as copied.
pub fn context_first(hits: Vec<Hit>, in_view: impl Fn(&str) -> bool) -> Vec<Hit> {
    let mut keyed: Vec<((bool, u16, u16, bool), Hit)> = hits
        .into_iter()
        .map(|hit| {
            let near = in_view(hit.id());
            let coarse = coarse_tier(&hit);
            let lifted = if near && coarse >= 2 { coarse - 1 } else { coarse };
            // In the exact tier the finer tier (the title's or an alias's) still comes before the thing in view.
            let finer = if lifted == 0 { hit.matched.as_ref().map_or(0, |matched| u16::from(matched.tier.rank())) } else { 0 };
            ((!hit.learned, lifted, finer, !near), hit)
        })
        .collect();
    keyed.sort_by_key(|(key, _)| *key);
    keyed.into_iter().map(|(_, hit)| hit).collect()
}

#[cfg(test)]
mod tests {
    use quickpick::{Candidate, Query, Ranker, Store};

    use super::*;

    /// What a body offers is a row each, saying what Enter does, read back from its id; the people it went to are
    /// person rows, each once, without the sender or the account's own addresses.
    #[test]
    fn a_bodys_own_buttons_and_its_people_are_rows() {
        let rows = body_rows(7, &[BodyAct::LoadRemote, BodyAct::HideQuote, BodyAct::Decline]);
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Load Remote Content", "Hide Quoted Text", "Decline Invitation"]);
        assert!(rows.iter().all(|row| !row.opens && row.kind == RowKind::Command), "Enter does it, nothing more to ask");
        let rest = rows[1].id.strip_prefix(&format!("{BODY_ROW}:")).expect("a body row");
        assert_eq!(body_pick(rest), Some((7, BodyAct::HideQuote)));
        assert_eq!(body_pick("7:nothing"), None);
        for act in BodyAct::ALL {
            assert_eq!(BodyAct::parse(act.key()), Some(act));
        }
        let people = [("John Smith", "john@example.org"), ("", "Anna@example.org"), ("Me", "me@example.org"), ("John", "JOHN@example.org")];
        let rows = recipient_rows(&people, "anna@example.org", &["me@example.org".to_owned()]);
        assert_eq!(rows.len(), 1, "the sender, the account and a second John left out: {rows:?}");
        assert_eq!(rows[0].title, "John Smith");
        assert_eq!(rows[0].detail.as_deref(), Some("To · john@example.org"));
        assert!(rows[0].opens);
    }
    use crate::goto::{event_row, place_row};

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    const EVERY: [Here; 4] = [Here::Mail, Here::Viewer, Here::Calendar, Here::Contacts];

    /// What every window gathers alike: the places, the people, the events, the settings.
    fn shared() -> Parts {
        Parts {
            places: vec![place_row("inbox", "Inbox", None, None)],
            people: vec![person_row("Peter Berg", Some("peter@example.org"), None, None), person_row("Anna", None, Some("u/7"), None)],
            events: vec![event_row("u/c/e", "Lunch", "Fri 8 Jan, 12:30", "Work")],
            settings: vec![Row::new("set:theme", RowKind::Setting, "Style")],
            ..Parts::default()
        }
    }

    #[test]
    fn the_list_is_the_same_in_every_window() {
        let lists: Vec<Vec<Row>> = EVERY.iter().map(|here| list(*here, Platform::Linux, shared())).collect();
        let without_keys = |rows: &[Row]| rows.iter().map(|row| (row.id.clone(), row.title.clone())).collect::<Vec<_>>();
        // Every window offers the others; the one it is in is where Go To already is.
        let shared_rows = |rows: &[Row]| without_keys(rows).into_iter().filter(|(id, _)| !id.ends_with("-window")).collect::<Vec<_>>();
        for (here, rows) in EVERY.iter().zip(&lists) {
            assert_eq!(shared_rows(rows), shared_rows(&lists[0]), "{here:?}: the same rows, titles and order");
        }
        let firsts: Vec<&str> = lists[0].iter().take(4).map(|row| row.id.as_str()).collect();
        assert_eq!(firsts, ["place:inbox", "person:peter@example.org", "contact:u/7", "event:u/c/e"]);
        assert_eq!(lists[0].last().map(|row| row.id.as_str()), Some("set:theme"), "the settings last");
        let app = |here: Here| titles(&app_rows(here, Platform::Linux)).into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(app(Here::Mail), ["New Message", "New Event", "New Contact", "Go to Calendar", "Go to Contacts", "Refresh", "Preferences…"]);
        assert_eq!(app(Here::Calendar), ["New Message", "New Event", "New Contact", "Go to Mail", "Go to Contacts", "Refresh", "Preferences…"]);
    }

    /// Go To from outside a window: no thing in view, every app command, no window's key.
    #[test]
    fn go_to_from_anywhere_offers_every_app_command_and_no_window_s_key() {
        let rows = list(Here::Outside, Platform::Linux, shared());
        let app: Vec<&str> = rows.iter().filter(|row| row.id.starts_with("cmd:")).map(|row| row.title.as_str()).collect();
        assert_eq!(app, ["New Message", "New Event", "New Contact", "Go to Mail", "Go to Calendar", "Go to Contacts", "Refresh", "Preferences…"]);
        assert!(rows.iter().all(|row| row.key.is_none() && !row.in_view), "no key works outside a window, nothing is in view");
        assert_eq!(key_in(Here::Outside, "search-messages", Platform::Linux), None);
    }

    /// Each kind of row opens only the window it needs: a composer alone for New Message, a viewer for a message from
    /// outside a window, Preferences alone for a setting, the Mail window only for what is done in it.
    #[test]
    fn each_row_needs_only_its_window() {
        let cases = [
            ("cmd:new-message", Needs::Composer),
            ("act:new-message", Needs::Composer),
            ("act:email-attendees", Needs::Composer),
            ("cmd:new-event", Needs::Calendar),
            ("act:open-event", Needs::Calendar),
            ("act:duplicate", Needs::Calendar),
            ("act:new-event-with", Needs::Calendar),
            ("calendar-shown:u/c", Needs::Calendar),
            ("cmd:calendar-window", Needs::Calendar),
            ("cmd:new-contact", Needs::Contacts),
            ("act:show-contact", Needs::Contacts),
            ("act:edit-contact", Needs::Contacts),
            ("act:add-contact", Needs::Contacts),
            ("cmd:contacts-window", Needs::Contacts),
            ("cmd:preferences", Needs::Preferences),
            ("set:theme", Needs::Preferences),
            ("place:inbox", Needs::Mail),
            ("search:", Needs::Mail),
            ("act:show-mail", Needs::Mail),
            ("cmd:mail-window", Needs::Mail),
            ("person:a@example.org", Needs::InPlace),
            ("contact:u/7", Needs::InPlace),
            ("event:u/c/e", Needs::InPlace),
            ("act:events-with", Needs::InPlace),
            ("act:add-existing-contact", Needs::InPlace),
            ("into:u/7", Needs::Contacts),
            ("act:copy-address", Needs::Nothing),
            ("act:accept", Needs::Nothing),
            ("act:join", Needs::Nothing),
        ];
        for (id, wanted) in cases {
            assert_eq!(needs(Here::Outside, id), wanted, "{id}");
        }
        assert_eq!(needs(Here::Outside, "act:show-message"), Needs::Viewer, "outside a window, a message in a viewer");
        assert_eq!(needs(Here::Outside, "act:show-invitation"), Needs::Viewer);
        assert_eq!(needs(Here::Calendar, "act:show-message"), Needs::Mail, "from a window, in the Mail window");
        assert_eq!(needs(Here::Calendar, "cmd:new-message"), Needs::Composer, "the same from every window");
    }

    #[test]
    fn a_key_shows_only_in_the_window_whose_key_it_is() {
        let key = |here: Here, id: &str| app_rows(here, Platform::Linux).into_iter().find(|row| row.id == id).and_then(|row| row.key);
        assert_eq!(key(Here::Mail, "cmd:new-message").as_deref(), Some("<Control>n"));
        assert_eq!(key(Here::Calendar, "cmd:new-message"), None, "Ctrl+N is New Event there");
        assert_eq!(key(Here::Calendar, "cmd:new-event").as_deref(), Some("<Control>n"));
        assert_eq!(key(Here::Contacts, "cmd:new-contact").as_deref(), Some("<Control>n"));
        let duplicate = event_actions(EventFacts { can_change: true, ..EventFacts::default() });
        let in_calendar = keyed(duplicate.clone(), Here::Calendar, Platform::Linux);
        let in_mail = keyed(duplicate, Here::Mail, Platform::Linux);
        let key_of = |rows: &[Row]| rows.iter().find(|row| row.id == "act:duplicate").and_then(|row| row.key.clone());
        assert_eq!(key_of(&in_calendar).as_deref(), Some("<Control>d"));
        assert_eq!(key_of(&in_mail), None, "Ctrl+D stars mail");
        assert_eq!(titles(&in_calendar), ["Open", "Duplicate"], "the titles stay");
    }

    #[test]
    fn a_window_s_own_command_gives_way_to_the_thing_in_view_and_the_app_s_show_once() {
        let event = in_view(keyed(event_actions(EventFacts { can_change: true, ..EventFacts::default() }), Here::Calendar, Platform::Linux), Some("Lunch"));
        let commands = vec![
            Row::new("cmd:duplicate-event", RowKind::Command, "Duplicate “Lunch”"),
            Row::new("cmd:edit-event", RowKind::Command, "Edit “Lunch”…"),
            Row::new("cmd:new-event", RowKind::Command, "New Event"),
            Row::new("cmd:mail-window", RowKind::Command, "Go to Mail"),
        ];
        let rows = list(Here::Calendar, Platform::Linux, Parts { in_view: event, commands, ..shared() });
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(&ids[..2], ["act:open-event", "act:duplicate"], "the thing in view first");
        assert!(!ids.contains(&"cmd:duplicate-event"), "its action stands for it, with its key");
        assert!(ids.contains(&"cmd:edit-event"), "what the list does not hold stays");
        assert_eq!(ids.iter().filter(|id| **id == "cmd:new-event").count(), 1);
        assert_eq!(rows[1].detail.as_deref(), Some("Lunch"), "which event");
        assert_eq!(rows[1].title, "Duplicate", "the title the event's own list has");
        assert!(rows[..2].iter().all(|row| row.in_view) && rows[2..].iter().all(|row| !row.in_view));
        // Without the event in view the command stays, with its own title.
        let rows = list(Here::Calendar, Platform::Linux, Parts { commands: vec![Row::new("cmd:duplicate-event", RowKind::Command, "Duplicate “Lunch”")], ..shared() });
        assert!(rows.iter().any(|row| row.id == "cmd:duplicate-event"));
    }

    #[test]
    fn a_person_s_actions_are_one_list_wherever_they_are_met() {
        let contact = PersonFacts { has_address: true, in_contacts: true, events: 0 };
        assert_eq!(titles(&person_actions(contact)), ["Show Mail", "New Message", "Show Contact", "Edit Contact", "New Event With…", "Copy Address"]);
        let stranger = PersonFacts { in_contacts: false, ..contact };
        assert_eq!(
            titles(&person_actions(stranger)),
            ["Show Mail", "New Message", "Add to Contacts…", "Add to Existing Contact…", "New Event With…", "Copy Address"]
        );
        let existing = person_actions(stranger).into_iter().find(|row| row.id == "act:add-existing-contact").expect("Add to Existing Contact…");
        assert!(existing.opens, "Enter opens the list of contacts in place");
        let card = PersonFacts { has_address: false, in_contacts: true, events: 0 };
        assert_eq!(titles(&person_actions(card)), ["Show Contact", "Edit Contact"], "without an address, the card alone");
        let met = person_actions(PersonFacts { events: 2, ..contact });
        assert_eq!(titles(&met), ["Show Mail", "New Message", "Show Contact", "Edit Contact", "New Event With…", "Events", "Copy Address"]);
        let events = met.iter().find(|row| row.id == "act:events-with").expect("Events");
        assert!(events.opens && events.detail.as_deref() == Some("2 events"), "a list in place, saying how many");
        assert!(met.iter().filter(|row| row.id != "act:events-with").all(|row| !row.opens && row.key.is_none()));
        assert!(person_actions(contact).iter().all(|row| row.id != "act:add-existing-contact"), "a contact already has a card");
        // In Contacts, with the contact in view, Edit Contact shows the window's key.
        let keyed_rows = keyed(person_actions(contact), Here::Contacts, Platform::Linux);
        assert_eq!(keyed_rows.iter().find(|row| row.id == "act:edit-contact").and_then(|row| row.key.as_deref()), Some("<Control>l"));
        assert_eq!(titles(&keyed_rows), titles(&person_actions(contact)));
    }

    #[test]
    fn the_contacts_an_address_can_join_say_their_addresses() {
        use crate::contacts::Entry;
        let entry = |id: u64, name: &str, emails: &[&str], whose: Option<&str>| Entry {
            user_id: "u".to_owned(),
            id,
            name: name.to_owned(),
            emails: emails.iter().map(|email| (*email).to_owned()).collect(),
            whose: whose.map(str::to_owned),
        };
        let rows = existing_contact_rows(&[
            entry(3, "bob Berg", &["bob@example.org"], None),
            entry(1, "Anna Berg", &["anna@example.org", "anna@acme.example"], Some("Work")),
            entry(2, "", &["zed@example.org"], None),
            entry(4, "", &[], None),
            entry(5, "Anna Berg", &["anna@home.example"], Some("Home")),
        ]);
        assert_eq!(titles(&rows), ["Anna Berg", "Anna Berg", "bob Berg", "No Name", "zed@example.org"]);
        assert_eq!(rows[0].detail.as_deref(), Some("anna@example.org, anna@acme.example · Work"), "the addresses tell two Annas apart");
        assert_eq!(rows[1].detail.as_deref(), Some("anna@home.example · Home"));
        assert_eq!(rows[3].detail.as_deref(), Some("No address"));
        assert!(rows.iter().all(|row| row.kind == RowKind::Person && !row.opens && row.key.is_none() && !row.destructive && row.note.is_none()));
        assert_eq!(existing_contact_key(&rows[0].id), Some("u/1"));
        assert_eq!(existing_contact_key("person:a@example.org"), None);
    }

    #[test]
    fn a_person_row_says_their_work_from_their_card() {
        assert_eq!(person_work(Some("Designer"), Some("Acme, Sales")).as_deref(), Some("Designer · Acme, Sales"));
        assert_eq!(person_work(None, Some(" Acme ")).as_deref(), Some("Acme"));
        assert_eq!(person_work(Some("Designer"), Some("  ")).as_deref(), Some("Designer"));
        assert_eq!(person_work(None, None), None);
    }

    #[test]
    fn a_person_row_says_which_one_and_opens_their_actions() {
        let peter = person_row("Peter Berg", Some("peter@example.org"), Some("u/1"), Some("Work"));
        assert_eq!((peter.id.as_str(), peter.detail.as_deref()), ("person:peter@example.org", Some("peter@example.org · Work")));
        assert!(peter.opens && peter.kind == RowKind::Person);
        assert_eq!(peter.spoken(None), "Peter Berg, peter@example.org · Work, Person, opens a list");
        assert_eq!(person_row("", Some("a@example.org"), None, None).title, "a@example.org");
        let card = person_row("", None, Some("u/9"), None);
        assert_eq!((card.title.as_str(), card.id.as_str()), ("No Name", "contact:u/9"));
        assert_eq!(person_address("person:a@example.org"), Some("a@example.org"));
        assert_eq!(person_address("contact:u/9"), None);
    }

    #[test]
    fn things_lead_to_each_other_through_levels() {
        // A message to its sender.
        let sender = sender_row("Anna Berg", "anna@example.org").expect("a sender");
        assert!(sender.opens && sender.kind == RowKind::Person && sender.id == "person:anna@example.org");
        assert_eq!(sender.detail.as_deref(), Some("From · anna@example.org"));
        assert!(sender_row("", " ").is_none());
        // An event to its organiser and attendees, the account's own address left out, each once.
        let own = ["me@example.org".to_owned()];
        let people = event_people(
            Some(("Anna Berg", "anna@example.org")),
            &[("Me", "ME@example.org"), ("", "bob@example.org"), ("Anna", "Anna@example.org")],
            &own,
        );
        assert_eq!(titles(&people), ["Anna Berg", "bob@example.org"]);
        assert_eq!(people[0].detail.as_deref(), Some("Organiser · anna@example.org"));
        assert_eq!(people[1].detail.as_deref(), Some("Attendee · bob@example.org"));
        assert!(people.iter().all(|row| row.opens && row.id.starts_with("person:")), "Enter opens their actions in place");
        let many: Vec<(String, String)> = (0..9).map(|at| (format!("P{at}"), format!("p{at}@example.org"))).collect();
        let many: Vec<(&str, &str)> = many.iter().map(|(name, address)| (name.as_str(), address.as_str())).collect();
        assert_eq!(event_people(None, &many, &[]).len(), PEOPLE_SHOWN, "about seven rows: Email Attendees… writes to all");
        // A person to the events with them.
        let rows = person_actions(PersonFacts { has_address: true, in_contacts: false, events: 1 });
        assert!(rows.iter().any(|row| row.id == "act:events-with" && row.opens));
    }

    /// An event's right click: the one list's actions and the window's, the frequent first, Delete alone at the end.
    #[test]
    fn the_mac_says_invitees_where_gnome_says_attendees() {
        let facts = EventFacts { attendees: true, can_change: true, ..EventFacts::default() };
        let rows = in_mac_words(event_actions(facts));
        assert!(rows.iter().any(|row| row.title == EMAIL_INVITEES), "{:?}", rows.iter().map(|row| &row.title).collect::<Vec<_>>());
        assert!(event_actions(facts).iter().any(|row| row.title == "Email Attendees…"), "GNOME keeps its word");
        let people = in_mac_words(event_people(Some(("Ann", "ann@example.org")), &[("Bob", "bob@example.org")], &[]));
        assert_eq!(people[0].detail.as_deref(), Some("Organiser · ann@example.org"));
        assert_eq!(people[1].detail.as_deref(), Some("Invitee · bob@example.org"));
        assert_eq!(mac_title("Duplicate"), "Duplicate");
    }

    #[test]
    fn an_event_s_right_click_is_ordered_for_a_menu() {
        let titles = |facts: EventFacts, asks: bool| -> Vec<Vec<String>> {
            event_menu(facts, asks).into_iter().map(|group| group.into_iter().map(|(_, title)| title).collect()).collect()
        };
        let own = EventFacts { can_change: true, ..EventFacts::default() };
        assert_eq!(titles(own, false), [vec!["Open"], vec!["Edit…", "Duplicate", "Copy"], vec!["Delete"]]);
        assert_eq!(titles(own, true).last(), Some(&vec!["Delete…".to_owned()]), "a repeating event asks which first");
        let invited = EventFacts { link: true, invited: Some(Some(crate::invitations::Answer::Yes)), attendees: true, ..EventFacts::default() };
        assert_eq!(
            titles(invited, false),
            [vec!["Open", "Join Meeting"], vec!["Copy"], vec!["Maybe", "Decline"], vec!["Show Invitation in Mail", "Email Attendees…"]],
            "an invitation: its answers but the one given, no Edit… or Delete, which only the organiser has"
        );
        // An invitee may take the invitation off their calendar: Remove from Calendar alone at the end, where Delete
        // is the organiser's; never both, and never where the calendar is read-only.
        let removable = EventFacts { can_remove: true, ..invited };
        assert_eq!(
            titles(removable, false),
            [vec!["Open", "Join Meeting"], vec!["Copy"], vec!["Maybe", "Decline"], vec!["Show Invitation in Mail", "Email Attendees…"], vec!["Remove from Calendar"]]
        );
        assert_eq!(titles(removable, true).last(), Some(&vec!["Remove from Calendar".to_owned()]), "never asked first, repeating or not");
        assert!(!event_menu(EventFacts { can_change: true, can_remove: true, ..invited }, false).iter().flatten().any(|(id, _)| id == "act:remove"), "the organiser deletes");
        // Every action of the one list is in the menu.
        let all = EventFacts { link: true, invited: Some(None), cancelled: false, can_change: true, can_remove: false, attendees: true, from_message: true };
        let menu: Vec<String> = event_menu(all, true).into_iter().flatten().map(|(id, _)| id).collect();
        assert!(event_actions(all).iter().all(|row| menu.contains(&row.id)), "{menu:?}");
    }

    #[test]
    fn an_event_s_menu_shows_the_window_s_keys() {
        let keys = |platform| -> Vec<(String, Option<String>)> {
            let all = EventFacts { link: true, invited: None, cancelled: false, can_change: true, can_remove: false, attendees: true, from_message: false };
            event_menu(all, false).into_iter().flatten().map(|(id, _)| (id.clone(), event_menu_key(&id, platform))).collect()
        };
        let linux = keys(Platform::Linux);
        let key = |id: &str| linux.iter().find(|(known, _)| known == id).and_then(|(_, key)| key.clone());
        assert_eq!(key("act:open-event").as_deref(), Some("Return"));
        assert_eq!(key("act:join").as_deref(), Some("<Control>j"));
        assert_eq!(key("act:edit").as_deref(), Some("<Control>e"));
        assert_eq!(key("act:duplicate").as_deref(), Some("<Control>d"));
        assert_eq!(key("act:copy").as_deref(), Some("<Control>c"));
        assert_eq!(key("act:delete").as_deref(), Some("Delete"));
        assert_eq!(key("act:email-attendees"), None, "no key of its own");
        assert_eq!(event_menu_key("act:remove", Platform::Linux), None, "Delete does not remove an invitation");
        assert_eq!(event_menu_key("act:accept", Platform::Linux), None);
        let mac = keys(Platform::Mac);
        assert!(mac.iter().any(|(id, key)| id == "act:duplicate" && key.as_deref() == Some("⌘D")));
    }

    #[test]
    fn an_event_s_actions_are_one_list() {
        let titles_of = |facts: EventFacts| event_actions(facts).into_iter().map(|row| row.title).collect::<Vec<_>>();
        assert_eq!(titles_of(EventFacts::default()), ["Open"]);
        assert_eq!(titles_of(EventFacts { link: true, ..EventFacts::default() }), ["Open", "Join Meeting"]);
        let invited = EventFacts { invited: Some(None), ..EventFacts::default() };
        assert_eq!(titles_of(invited), ["Open", "Accept", "Maybe", "Decline", "Show Invitation in Mail"]);
        let accepted = EventFacts { invited: Some(Some(crate::invitations::Answer::Yes)), ..EventFacts::default() };
        assert_eq!(titles_of(accepted), ["Open", "Maybe", "Decline", "Show Invitation in Mail"], "the answer given is not offered again");
        let cancelled = EventFacts { cancelled: true, ..invited };
        assert_eq!(titles_of(cancelled), ["Open", "Show Invitation in Mail"]);
        let from_mail = EventFacts { from_message: true, attendees: true, can_change: true, ..EventFacts::default() };
        assert_eq!(titles_of(from_mail), ["Open", "Show Message", "Email Attendees…", "Duplicate"]);
    }

    #[test]
    fn a_message_s_actions_keep_one_order_and_the_hover_buttons_order() {
        let context = commands::Context { selected: 1, unread: 1, place: Some(crate::places::Kind::Inbox), threads: true, conversation: true, ..commands::Context::default() };
        let rows = message_actions(Platform::Linux, &context);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.strip_prefix("cmd:").unwrap_or_default()).collect();
        assert_eq!(&ids[..6], ["open-in-window", "reply", "reply-all", "forward", "forward-as-attachment", "mark-read"]);
        assert!(rows.iter().all(|row| !row.in_view), "marked only once put at Go To's top level");
        // Ordered for a menu (maintainer, 2026-12-29): the frequent first, the sender's actions with Move to Spam, the
        // two exits after them, Delete Forever… last of all, alone.
        let order: Vec<&str> = MESSAGE_ACTIONS.iter().flat_map(|group| group.iter().copied()).collect();
        let at = |name: &str| order.iter().position(|known| *known == name).expect(name);
        assert!(at("star") < at("move-to") && at("label-as") < at("snooze") && at("snooze") < at("new-event-from-message"));
        assert!(at("new-event-from-message") < at("spam") && at("spam") < at("block-sender") && at("unsubscribe") < at("archive"));
        assert!(at("archive") < at("trash") && order.last() == Some(&"delete-forever"));
        assert_eq!(MESSAGE_ACTIONS.last().map(|group| group.len()), Some(1), "Delete Forever… in a group of its own");
        let exits = MESSAGE_ACTIONS.iter().find(|group| group.contains(&"archive")).expect("the exits");
        assert_eq!(*exits, ["archive", "trash"], "the two ways of done with this, together");
        // The table's message commands are in the same order, which `>` lists and Go To's ties follow.
        let table: Vec<&str> = commands::COMMANDS.iter().map(|definition| definition.name).filter(|name| order.contains(name)).collect();
        assert_eq!(table, order, "the table's order is the menus'");
        // Every name is a command of Mail's table.
        assert!(order.iter().all(|name| commands::definition(name).is_some()), "{order:?}");
        // A viewer offers what its table has; nothing selected, nothing.
        let viewer = message_actions(Platform::Linux, &commands::Context { viewer: true, ..context.clone() });
        assert!(viewer.iter().all(|row| row.id != "cmd:open-in-window"));
        assert!(message_actions(Platform::Linux, &commands::Context::default()).is_empty());
    }

    /// Go To in the Mail window with one message selected and shown (read or not), from Anna Berg, a label on it (Travel)
    /// and Trash a place with a verb of its name, as the Mail window gathers it.
    fn a_message_in_mail(unread: bool) -> Vec<Row> {
        let context = commands::Context {
            selected: 1,
            unread: usize::from(unread),
            place: Some(crate::places::Kind::Inbox),
            conversation: true,
            threads: true,
            ..commands::Context::default()
        };
        let mut near = message_actions(Platform::Linux, &context);
        near.extend(sender_row("Anna Berg", "anna@example.org"));
        let travel = crate::pickers::LabelTarget {
            key: "label:travel".to_owned(),
            name: "Travel".to_owned(),
            color: None,
            have: 1,
            each: vec![(0, 1)],
            make: Vec::new(),
            blocked: Vec::new(),
        };
        let parts = Parts {
            in_view: in_view(near, None),
            places: vec![
                place_row("inbox", "Inbox", Some(crate::places::Kind::Inbox), None),
                place_row("trash", "Trash", Some(crate::places::Kind::Trash), None).rank_offset(1),
                place_row("folder:bergen", "Bergen", Some(crate::places::Kind::Folder), None),
            ],
            verbs: crate::goto::label_rows(&[travel], 1, &[]),
            people: vec![person_row("Anna Andersen", Some("andersen@example.org"), Some("u/1"), None)],
            commands: commands::rows(Platform::Linux, &context),
            settings: crate::settings_rows::goto_rows(Platform::Linux),
            ..Parts::default()
        };
        list(Here::Mail, Platform::Linux, parts)
    }

    /// The IDs Go To shows for `typed` over `rows`, as `goto.rs` ranks them: the ranker, then [`context_first`].
    fn ranked(rows: &[Row], store: &Store, typed: &str) -> Vec<String> {
        let candidates: Vec<Candidate> = rows.iter().map(|row| Candidate::new(row.entry())).collect();
        let near = |id: &str| rows.iter().any(|row| row.id == id && row.in_view);
        let hits = Ranker::new(store, std::time::SystemTime::now()).rank(&Query::parse(typed), &candidates);
        context_first(hits, near).iter().map(|hit| hit.id().to_owned()).collect()
    }

    fn first(rows: &[Row], store: &Store, typed: &str) -> String {
        ranked(rows, store, typed).into_iter().next().unwrap_or_default()
    }

    /// The thing in view's rows count one coarse tier better than their match (maintainer, 2026-12-29): "unread" in a
    /// message gives Mark as Unread above the Unread Count setting, whose title begins with the word.
    #[test]
    fn the_thing_in_view_ranks_one_tier_better() {
        let read = a_message_in_mail(false);
        let store = Store::new();
        for typed in ["unread", "unr", "mark un"] {
            assert_eq!(first(&read, &store, typed), "cmd:mark-unread", "{typed}: {:?}", ranked(&read, &store, typed));
        }
        let unread = a_message_in_mail(true);
        assert_eq!(first(&unread, &store, "read"), "cmd:mark-read", "{:?}", ranked(&unread, &store, "read"));
        // Trash is a place and a verb: the verb on the message comes first (rule 4).
        assert_eq!(first(&read, &store, "trash"), "cmd:trash", "{:?}", ranked(&read, &store, "trash"));
        // The sender's surname is a word's start, lifted to a title's start and first there, above the folder Bergen.
        assert_eq!(first(&read, &store, "berg"), "person:anna@example.org", "{:?}", ranked(&read, &store, "berg"));
        // The rest keep their order: Show Unread Only (a word's start) after the setting (a title's start).
        let order = ranked(&read, &store, "unread");
        let at = |id: &str| order.iter().position(|shown| shown == id).unwrap_or(usize::MAX);
        assert!(at("set:unread-count") < at("cmd:show-unread"), "{order:?}");
    }

    /// Never above an exact match of another row, title or alias: the bump never reaches the exact tier.
    #[test]
    fn the_thing_in_view_never_rises_above_an_exact_match() {
        let read = a_message_in_mail(false);
        let store = Store::new();
        assert_eq!(first(&read, &store, "unread count"), "set:unread-count", "the setting's whole title");
        assert_eq!(first(&read, &store, "go to trash"), "place:trash");
        let rows = vec![
            Row::new("cmd:later", RowKind::Command, "Later Today").in_view(),
            Row::new("cmd:snooze", RowKind::Command, "Snooze…").aliases(["later"]),
            Row::new("place:archive", RowKind::Mailbox, "Archive"),
            Row::new("cmd:archive-older", RowKind::Command, "Archive Older…").in_view(),
        ];
        assert_eq!(ranked(&rows, &store, "later"), ["cmd:snooze", "cmd:later"], "another row's exact alias stays above");
        assert_eq!(ranked(&rows, &store, "archive"), ["place:archive", "cmd:archive-older"], "another row's exact title stays above");
    }

    /// What was learned for the text stays above the bump: Unread Count picked twice for "unread" comes first again.
    #[test]
    fn what_was_learned_for_the_text_stays_above_the_bump() {
        let read = a_message_in_mail(false);
        let mut store = Store::new();
        let now = std::time::SystemTime::now();
        let key = Query::parse("unread").key();
        store.picked("set:unread-count", &key, now);
        assert_eq!(first(&read, &store, "unread"), "cmd:mark-unread", "once is not learned");
        store.picked("set:unread-count", &key, now);
        assert_eq!(first(&read, &store, "unread"), "set:unread-count");
        assert_eq!(first(&read, &store, "unr"), "cmd:mark-unread", "learned for that text only");
    }

    /// Scattered letters take the same one step: to the tier of a match inside a word, first there, still below a
    /// word's start.
    #[test]
    fn a_scattered_letters_match_in_view_rises_one_tier() {
        let rows = vec![
            Row::new("act:duplicate", RowKind::Command, "Duplicate").in_view(),
            Row::new("cmd:diploma", RowKind::Command, "Diploma"),
            Row::new("cmd:sandplay", RowKind::Command, "Sandplay"),
            Row::new("cmd:new-dpl", RowKind::Command, "New dpl Thing"),
        ];
        let store = Store::new();
        assert_eq!(ranked(&rows, &store, "dpl"), ["cmd:new-dpl", "act:duplicate", "cmd:sandplay", "cmd:diploma"]);
    }

    /// Words that begin another row's title are not aliases: "new" finds what is new (New Message, New Event from
    /// Message), "remove" a label's Remove Label, never Mark as Unread or Move to Trash ahead of them by an exact alias.
    #[test]
    fn a_title_s_first_words_find_it_not_another_row_s_alias() {
        let read = a_message_in_mail(false);
        let store = Store::new();
        assert!(!ranked(&read, &store, "new").contains(&"cmd:mark-unread".to_owned()), "{:?}", ranked(&read, &store, "new"));
        assert_eq!(first(&read, &store, "remove"), "remove:label:travel", "{:?}", ranked(&read, &store, "remove"));
        // The words people use for the two still find them.
        for (typed, wanted) in [("unread", "cmd:mark-unread"), ("unseen", "cmd:mark-unread"), ("delete", "cmd:trash"), ("bin", "cmd:trash")] {
            assert_eq!(first(&read, &store, typed), wanted, "{typed}: {:?}", ranked(&read, &store, typed));
        }
    }

    /// No alias of a row is the first words of another row's title where both are in one list (a window's top level
    /// with its thing in view, a person's actions, an event's): typed, the alias's exact match (a tier above a title's
    /// start) would put the wrong row first. Two kinds of row an alias may go ahead of: a setting, found by its whole
    /// name and ranked after the commands anyway ("calendar" is Go to Calendar before a setting named Calendar…), and
    /// a destructive row, which asks first ("delete" is Move to Trash, whose key is Delete, before Delete Forever…).
    #[test]
    fn no_alias_is_the_start_of_another_row_s_title() {
        let person = person_actions(PersonFacts { has_address: true, in_contacts: true, events: 2 });
        let stranger = person_actions(PersonFacts { has_address: true, in_contacts: false, events: 0 });
        let event = event_actions(EventFacts { link: true, invited: Some(None), cancelled: false, can_change: true, can_remove: false, attendees: true, from_message: true });
        let settings = crate::settings_rows::goto_rows(Platform::Linux);
        let things = thing_rows(1, &[(2, "notes.pdf".to_owned())], &["https://example.org/a".to_owned()], |_| false);
        // The verbs on a selection and the places, whose titles go on with a name.
        let verbs = ["Go to", "Move to", "Label As", "Remove Label"].map(|title| Row::new(format!("verb:{title}"), RowKind::Command, title));
        let selection = commands::Context { selected: 2, unread: 1, starred: 1, ..commands::Context::default() };
        let mail: Vec<Row> = commands::COMMANDS.iter().map(|definition| definition.row(Platform::Linux, &selection)).collect();
        let top = |here: Here, own: Vec<Row>, near: Vec<Row>| -> Vec<Row> { own.into_iter().chain(near).chain(app_rows(here, Platform::Linux)).chain(settings.clone()).collect() };
        let lists = [
            ("Mail", top(Here::Mail, mail, things.into_iter().chain(verbs).collect())),
            ("Calendar", top(Here::Calendar, crate::calendar_commands::rows(Platform::Linux, &crate::calendar_commands::Context::default()), event.clone())),
            ("Contacts", top(Here::Contacts, crate::contacts_commands::rows(Platform::Linux, &crate::contacts_commands::Context::default()), person.clone())),
            ("a contact's actions", person),
            ("a sender's actions", stranger),
            ("an event's actions", event),
        ];
        let words = |text: &str| -> Vec<String> { text.trim_end_matches('…').to_lowercase().split_whitespace().map(str::to_owned).collect() };
        let mut found = Vec::new();
        for (list, rows) in &lists {
            for row in rows {
                for alias in &row.aliases {
                    let alias = words(alias);
                    let others = rows.iter().filter(|other| other.id != row.id && other.title != row.title && !other.destructive && other.kind != RowKind::Setting);
                    for other in others {
                        // An alias that is another row's whole title is no harm: the title's exact match is first.
                        let title = words(&other.title);
                        if title.starts_with(&alias) && title != alias {
                            found.push(format!("{list}: {}'s alias {alias:?} begins {}'s title", row.id, other.id));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "{found:#?}");
    }

    /// Refresh is found by the words people use for it, in every window, with the window's key.
    #[test]
    fn refresh_is_found_by_the_words_for_it() {
        for here in [Here::Mail, Here::Calendar, Here::Contacts] {
            let rows = list(here, Platform::Linux, shared());
            let candidates: Vec<Candidate> = rows.iter().map(|row| Candidate::new(row.entry())).collect();
            let store = Store::new();
            let ranker = Ranker::new(&store, std::time::SystemTime::now());
            for typed in ["refresh", "fetch", "sync", "reload", "check for new mail", "new mail"] {
                let ranked = ranker.rank(&Query::parse(typed), &candidates);
                assert_eq!(ranked.first().map(Hit::id), Some("cmd:refresh"), "{here:?}: \"{typed}\" finds Refresh first");
            }
            let refresh = rows.iter().find(|row| row.id == "cmd:refresh").expect("a Refresh row");
            assert_eq!(refresh.key.as_deref(), Some("<Control><Alt>r"), "{here:?}");
            assert_eq!(key_in(here, "refresh", Platform::Mac).as_deref(), Some("⌥⌘R"), "{here:?}");
        }
    }

    #[test]
    fn a_messages_files_and_links_are_rows_that_say_what_enter_does() {
        let files = [(7, "Report.pdf".to_owned()), (8, "Report.pdf.exe".to_owned())];
        let links = [
            "https://www.example.com/".to_owned(),
            "https://example.com/".to_owned(),
            "https://news.example.org/a/b?x=1".to_owned(),
            "https://news.example.org/unsubscribe".to_owned(),
            "mailto:anna@example.org".to_owned(),
            "https://news.example.org/unsubscribe".to_owned(),
        ];
        let never = |_: &str| false;
        let rows = thing_rows(3, &files, &links, never);
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Open Report.pdf",
                "Save Report.pdf…",
                "Open Report.pdf.exe…",
                "Save Report.pdf.exe…",
                "Open Link example.com",
                "Open Link news.example.org/a/b",
                "Open Link news.example.org/unsubscribe",
            ],
            "the same site and page twice is one row; a site with several links names the page; mailto is not a page; \
             a program asks before it opens"
        );
        assert_eq!(rows[0].id, "file-open:3:7");
        assert_eq!(rows[1].id, "file-save:3:7");
        assert_eq!(rows[4].id, "link:3:https://www.example.com/");
        assert!(rows.iter().all(|row| !row.opens && !row.verb), "a plain Enter on each");
        assert!(thing_rows(3, &[], &[], never).is_empty());
        let many: Vec<String> = (0..30).map(|at| format!("https://site{at}.example.com/")).collect();
        assert_eq!(thing_rows(3, &[], &many, never).len(), LINKS_LISTED);
    }

    /// A link row whose Enter will ask says "Open Link…"; the others "Open Link", so the row tells what Enter does.
    #[test]
    fn a_link_row_that_will_ask_says_so() {
        let links = ["https://paypa1-login.net/x".to_owned(), "https://example.com/".to_owned()];
        let rows = thing_rows(3, &[], &links, |href| href.contains("paypa1"));
        let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Open Link… paypa1-login.net", "Open Link example.com"]);
        let rows = thing_rows(3, &[], &links, |_| true);
        assert!(rows.iter().all(|row| row.title.starts_with("Open Link… ")), "Always asks before every link");
    }
}
