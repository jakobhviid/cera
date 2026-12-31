//! Drag and drop for the Mac's apps (`cera_wire::drag`, `docs/design/drag-and-drop.md`): what a drag carries in Cera's
//! own pasteboard type and gives other apps, the files it promised, and what Cera's items mean dropped on a target, as
//! GNOME's windows make them (`crate::drag`).
//!
//! A drag begun asks Proton nothing ([`DragRequest::Out`] reads what the views and the store hold): a drag cancelled or
//! dropped within Cera writes nothing. A file is made only when a receiving app asks for it ([`DragRequest::File`]):
//! contacts' `.vcf` from the cards the store holds (never a request, as GNOME's drag), an event's `.ics` from the store,
//! a message's `.eml` from its body as Save as File… reads it. Cera's own items carry the account and the key alone
//! ([`Carried`]): a drop reads the rest here.

use std::sync::Arc;

use cera_wire::composer::RecipientField;
use cera_wire::drag::{Carried, DragAnswer, DragKind, DragRequest, DropOnto, DropThen};
use cera_wire::messages::Route;

use super::Inner;
use crate::contacts::words::address_line;
use crate::contacts::{Entry, Style, export_file_name};
use crate::core::OpenAccount;
use crate::drag;

/// The answer to `request`, a file's bytes with it.
pub(super) async fn answer(inner: &Arc<Inner>, request: DragRequest) -> (DragAnswer, Vec<u8>) {
    match request {
        DragRequest::Out { kind, keys } => (out(inner, kind, &keys).await, Vec::new()),
        DragRequest::File { kind, keys, index } => file(inner, kind, &keys, index as usize).await,
        DragRequest::Over { carried, onto } => (over(inner, &read(&carried), &onto), Vec::new()),
        DragRequest::Drop { carried, onto } => dropped(inner, &read(&carried), &onto).await,
    }
}

fn refused(words: impl Into<String>) -> DragAnswer {
    DragAnswer::Refused { words: words.into() }
}

/// Cera's items as the pasteboard gave them back; anything else is left out.
fn read(carried: &[String]) -> Vec<Carried> {
    carried.iter().filter_map(|text| Carried::read(text)).collect()
}

// ---- contacts ----

/// The contacts `keys` names, as the Contacts views hold them (no request).
fn entries(inner: &Inner, keys: &[String]) -> Vec<Entry> {
    let Some(data) = inner.views.contacts_now() else { return Vec::new() };
    keys.iter().filter_map(|key| data.entry(key).cloned()).collect()
}

/// The contacts among `carried`: each with a name and their first address, as GNOME's drag holds them; those with no
/// address left out.
fn people(inner: &Inner, carried: &[Carried]) -> (Vec<Entry>, Vec<(String, String)>) {
    let keys: Vec<String> = carried.iter().filter(|item| item.kind == DragKind::Contacts).map(|item| item.key.clone()).collect();
    let entries = entries(inner, &keys);
    let people = entries.iter().filter_map(|entry| Some((entry.title(Style::FirstLast), entry.emails.first()?.clone()))).collect();
    (entries, people)
}

/// The one account all of `entries` are in, where they are in one.
fn one_account(entries: &[Entry]) -> Option<String> {
    let first = entries.first()?;
    entries.iter().all(|entry| entry.user_id == first.user_id).then(|| first.user_id.clone())
}

/// The account a contact's key names.
fn account_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(user, _)| user)
}

fn contacts_out(inner: &Inner, keys: &[String]) -> DragAnswer {
    let entries = entries(inner, keys);
    let Some(first) = entries.first() else { return refused(crate::contacts::words::NO_CONTACTS_TO_EXPORT) };
    let names: Vec<String> = entries.iter().map(|entry| entry.title(Style::FirstLast)).collect();
    let named: Vec<&str> = names.iter().map(String::as_str).collect();
    DragAnswer::Out {
        carried: entries.iter().map(|entry| Carried { kind: DragKind::Contacts, account: entry.user_id.clone(), key: entry.key() }.write()).collect(),
        files: vec![export_file_name(&named, jiff::Zoned::now().date())],
        text: entries.iter().map(address_line).collect::<Vec<_>>().join("\n"),
        title: first.title(Style::FirstLast),
        badge: (entries.len() > 1).then(|| entries.len().to_string()),
        refused: None,
    }
}

/// The contacts `keys` as one `.vcf`, from the cards the store holds: a contact whose cards it lacks is left out.
async fn contacts_file(inner: &Inner, keys: &[String]) -> (DragAnswer, Vec<u8>) {
    let entries = entries(inner, keys);
    let names: Vec<String> = entries.iter().map(|entry| entry.title(Style::FirstLast)).collect();
    let named: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut accounts: Vec<(String, Vec<u64>)> = Vec::new();
    for entry in &entries {
        match accounts.iter_mut().find(|(user, _)| *user == entry.user_id) {
            Some((_, ids)) => ids.push(entry.id),
            None => accounts.push((entry.user_id.clone(), vec![entry.id])),
        }
    }
    let mut text = String::new();
    for (user, ids) in accounts {
        let Some((open, _)) = super::contacts_write::open_of(inner, &user) else { continue };
        match open.export_stored_contacts(&ids).await {
            Ok(one) => text.push_str(&one.text),
            Err(error) => return (refused(crate::contacts::words::export_failed(&error)), Vec::new()),
        }
    }
    if text.is_empty() {
        return (refused(crate::contacts::words::NOTHING_EXPORTED), Vec::new());
    }
    (DragAnswer::File { name: export_file_name(&named, jiff::Zoned::now().date()) }, text.into_bytes())
}

// ---- events ----

fn events_out(inner: &Inner, keys: &[String]) -> DragAnswer {
    let zone = super::calendar::zone_shown();
    let clock = super::calendar_edit::clock_of(inner, &zone);
    let found: Vec<_> = keys.iter().filter_map(|key| inner.calendars.found(crate::calendar_window::item_key(key))).collect();
    let Some(first) = found.first() else { return refused("That event is no longer shown") };
    let title = super::calendar_edit::title_of(&first.item);
    DragAnswer::Out {
        carried: found
            .iter()
            .map(|found| Carried { kind: DragKind::Events, account: found.item.user_id.clone(), key: found.item.key(&zone) }.write())
            .collect(),
        files: found.iter().map(|found| drag::event_file_name(&super::calendar_edit::title_of(&found.item))).collect(),
        text: found
            .iter()
            .map(|found| {
                let occurrence = &found.item.occurrence;
                cera_calendar::quick::drag_text(&super::calendar_edit::title_of(&found.item), &occurrence.occurrence.when, occurrence.location.as_deref(), &zone, &clock)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        title,
        badge: (found.len() > 1).then(|| found.len().to_string()),
        refused: None,
    }
}

/// The event `key`'s `.ics` from the store, named by its title, and its details as text.
async fn event_ics(inner: &Inner, key: &str) -> Result<(String, String, String), String> {
    let found = inner.calendars.found(crate::calendar_window::item_key(key)).ok_or_else(|| "That event is no longer shown".to_owned())?;
    let title = super::calendar_edit::title_of(&found.item);
    let zone = super::calendar::zone_shown();
    let clock = super::calendar_edit::clock_of(inner, &zone);
    let occurrence = &found.item.occurrence;
    let words = cera_calendar::quick::drag_text(&title, &occurrence.occurrence.when, occurrence.location.as_deref(), &zone, &clock);
    let ics = found.open.event_ics(&crate::calendar_edits::target(occurrence)).await.map_err(|problem| crate::calendar_edits::read_failed(&problem))?;
    Ok((drag::event_file_name(&title), ics, words))
}

// ---- messages ----

/// The messages of the Mail rows `keys`, from the store: each with its open account, id and subject; a conversation's
/// all but its drafts. `drafts` where a row is a draft; `expires` where a message would outlive its copy.
struct Messages {
    each: Vec<(Arc<OpenAccount>, u64, String)>,
    rows: usize,
    threads: bool,
    first: String,
    drafts: bool,
}

async fn messages_of(inner: &Inner, keys: &[String]) -> Result<Messages, String> {
    let mut found = Messages { each: Vec::new(), rows: 0, threads: true, first: String::new(), drafts: false };
    for key in keys {
        let Some((user, _, conversation, id)) = super::mailbox::read_key(key) else { continue };
        let Some((open, _)) = super::contacts_write::open_of(inner, user) else { continue };
        let stored = open.stored_thread(id, conversation).await.map_err(|error| error.to_string())?;
        let crate::threads::Stored::Messages(messages) = stored else { continue };
        found.rows += 1;
        found.threads &= conversation;
        if found.first.is_empty() {
            found.first = messages.last().map(|message| message.subject.clone()).unwrap_or_default();
        }
        if !conversation && messages.iter().any(|message| message.draft) {
            found.drafts = true;
        }
        found.each.extend(messages.into_iter().filter(|message| !message.draft).map(|message| (Arc::clone(&open), message.id, message.subject)));
    }
    Ok(found)
}

async fn messages_out(inner: &Inner, keys: &[String]) -> DragAnswer {
    let found = match messages_of(inner, keys).await {
        Ok(found) => found,
        Err(why) => return refused(why),
    };
    if found.rows == 0 {
        return refused("Those messages are no longer listed");
    }
    let (title, badge) = drag::icon_words(&found.first, found.rows);
    let carried = keys.iter().filter_map(|key| Some(Carried { kind: DragKind::Messages, account: super::mailbox::read_key(key)?.0.to_owned(), key: key.clone() }.write())).collect();
    let mut refused_out = found.drafts.then(|| drag::DRAFTS_NOT_OUT.to_owned());
    for (open, id, _) in &found.each {
        if refused_out.is_some() {
            break;
        }
        if open.message_expires(*id).await.ok().flatten().is_some() {
            refused_out = Some(drag::EXPIRES_NOT_OUT.to_owned());
        }
    }
    let files = if refused_out.is_some() { Vec::new() } else { found.each.iter().map(|(_, _, subject)| crate::forwarding::eml_name(subject)).collect() };
    DragAnswer::Out { carried, files, text: String::new(), title, badge, refused: refused_out }
}

/// The message's `.eml` as Save as File… makes it; an expiring one is refused when it is to leave Cera (`out`).
async fn message_eml(open: &OpenAccount, id: u64, out: bool) -> Result<(String, Vec<u8>), String> {
    if out && open.message_expires(id).await.ok().flatten().is_some() {
        return Err(drag::EXPIRES_NOT_OUT.to_owned());
    }
    let (name, _, eml) = open.message_as_eml(id).await.map_err(|error| format!("The message could not be read: {error}"))?;
    Ok((name, eml))
}

// ---- the requests ----

async fn out(inner: &Inner, kind: DragKind, keys: &[String]) -> DragAnswer {
    match kind {
        DragKind::Contacts => contacts_out(inner, keys),
        DragKind::Events => events_out(inner, keys),
        DragKind::Messages => messages_out(inner, keys).await,
    }
}

async fn file(inner: &Inner, kind: DragKind, keys: &[String], index: usize) -> (DragAnswer, Vec<u8>) {
    match kind {
        DragKind::Contacts => contacts_file(inner, keys).await,
        DragKind::Events => {
            let Some(key) = keys.get(index) else { return (refused("Nothing more to give"), Vec::new()) };
            match event_ics(inner, key).await {
                Ok((name, ics, _)) => (DragAnswer::File { name }, ics.into_bytes()),
                Err(why) => (refused(why), Vec::new()),
            }
        }
        DragKind::Messages => {
            let found = match messages_of(inner, keys).await {
                Ok(found) => found,
                Err(why) => return (refused(why), Vec::new()),
            };
            if found.drafts {
                return (refused(drag::DRAFTS_NOT_OUT), Vec::new());
            }
            let Some((open, id, _)) = found.each.get(index) else { return (refused("Nothing more to give"), Vec::new()) };
            match message_eml(open, *id, true).await {
                Ok((name, eml)) => (DragAnswer::File { name }, eml),
                Err(why) => (refused(why), Vec::new()),
            }
        }
    }
}

/// What the kinds of `carried` are, all one where they are.
fn kind_of(carried: &[Carried]) -> Option<DragKind> {
    let first = carried.first()?.kind;
    carried.iter().all(|item| item.kind == first).then_some(first)
}

/// Whom the contacts dropped are, as a word: "Anna Berg", "3 contacts".
fn whom(people: &[(String, String)]) -> String {
    match people {
        [(name, address)] => if name.trim().is_empty() { address.clone() } else { name.trim().to_owned() },
        _ => drag::cards_words(people.len()),
    }
}

/// What dropping contacts where they are written to or invited says, or why not: none has an address.
fn contacts_words(entries: &[Entry], people: &[(String, String)], said: impl Fn(&str) -> String) -> DragAnswer {
    if people.is_empty() {
        let first = entries.first().map(|entry| entry.title(Style::FirstLast)).unwrap_or_default();
        return DragAnswer::Over { words: drag::no_address(&first), refused: true };
    }
    DragAnswer::Over { words: said(&whom(people)), refused: false }
}

fn over(inner: &Inner, carried: &[Carried], onto: &DropOnto) -> DragAnswer {
    let not = |words: &str| DragAnswer::Over { words: words.to_owned(), refused: true };
    let Some(kind) = kind_of(carried) else { return not("Nothing here can be dropped") };
    match (onto, kind) {
        (DropOnto::Grid { .. }, DragKind::Contacts) => {
            let (entries, people) = people(inner, carried);
            if people.is_empty() {
                return contacts_words(&entries, &people, |_| String::new());
            }
            DragAnswer::Over { words: drag::with_whom(&people), refused: false }
        }
        (DropOnto::Grid { .. }, _) => not(drag::GRID_TAKES_CONTACTS),
        (DropOnto::Field { field }, DragKind::Contacts) => {
            let (entries, people) = people(inner, carried);
            contacts_words(&entries, &people, |who| format!("Add {who} to {}", field_name(*field)))
        }
        (DropOnto::Field { .. }, _) => not(FIELDS_TAKE_CONTACTS),
        (DropOnto::NewMessage, DragKind::Contacts) => {
            let (entries, people) = people(inner, carried);
            contacts_words(&entries, &people, |who| format!("New Message to {who}"))
        }
        (DropOnto::NewMessage, _) => not(FIELDS_TAKE_CONTACTS),
        (DropOnto::Composer, DragKind::Messages) => DragAnswer::Over { words: drag::attach_words(carried.len(), threads(carried)), refused: false },
        (DropOnto::Composer, DragKind::Events) => DragAnswer::Over { words: drag::EVENT_ATTACH_WORDS.to_owned(), refused: false },
        (DropOnto::Composer, DragKind::Contacts) => not(FIELDS_TAKE_CONTACTS),
    }
}

/// Whether every message row carried is a conversation, by its key.
fn threads(carried: &[Carried]) -> bool {
    carried.iter().all(|item| super::mailbox::read_key(&item.key).is_some_and(|(_, _, conversation, _)| conversation))
}

/// What a recipient field takes, said where something else is dropped on it.
const FIELDS_TAKE_CONTACTS: &str = "Only contacts can be dropped here: drop them on To, Cc or Bcc";

fn field_name(field: RecipientField) -> &'static str {
    match field {
        RecipientField::To => "To",
        RecipientField::Cc => "Cc",
        RecipientField::Bcc => "Bcc",
    }
}

async fn dropped(inner: &Inner, carried: &[Carried], onto: &DropOnto) -> (DragAnswer, Vec<u8>) {
    if let DragAnswer::Over { words, refused: true } = over(inner, carried, onto) {
        return (refused(words), Vec::new());
    }
    match onto {
        DropOnto::Grid { .. } => (refused("A drop on the grid is Calendar's"), Vec::new()),
        DropOnto::Field { field } => {
            let (_, people) = people(inner, carried);
            let text = people.iter().map(|(name, address)| if name.trim().is_empty() { address.clone() } else { format!("{} <{address}>", name.trim()) }).collect::<Vec<_>>().join(", ");
            (DragAnswer::Dropped { then: DropThen::Tokens { field: *field, text } }, Vec::new())
        }
        DropOnto::NewMessage => {
            let (entries, people) = people(inner, carried);
            let account = one_account(&entries).or_else(|| carried.first().map(|item| account_of(&item.key).to_owned())).unwrap_or_default();
            let to = people.into_iter().map(|(_, address)| address).collect();
            let route = Route::NewMessageTo { account, to, subject: String::new() };
            (DragAnswer::Dropped { then: DropThen::Route { route } }, Vec::new())
        }
        DropOnto::Composer => match kind_of(carried) {
            Some(DragKind::Messages) => {
                let keys: Vec<String> = carried.iter().map(|item| item.key.clone()).collect();
                let found = match messages_of(inner, &keys).await {
                    Ok(found) => found,
                    Err(why) => return (refused(why), Vec::new()),
                };
                if found.drafts {
                    return (refused(drag::DRAFTS_NOT_OUT), Vec::new());
                }
                let (mut names, mut sizes, mut tail) = (Vec::new(), Vec::new(), Vec::new());
                // Within Cera an expiring message may be attached: the composer keeps it in Proton.
                for (open, id, _) in &found.each {
                    match message_eml(open, *id, false).await {
                        Ok((name, eml)) => {
                            names.push(name);
                            sizes.push(eml.len() as u64);
                            tail.extend_from_slice(&eml);
                        }
                        Err(why) => return (refused(why), Vec::new()),
                    }
                }
                let said = drag::attached_words(names.len());
                (DragAnswer::Dropped { then: DropThen::Attach { names, sizes, text: None, said } }, tail)
            }
            Some(DragKind::Events) => {
                let (mut names, mut sizes, mut tail, mut words) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for item in carried {
                    match event_ics(inner, &item.key).await {
                        Ok((name, ics, said)) => {
                            names.push(name);
                            sizes.push(ics.len() as u64);
                            tail.extend_from_slice(ics.as_bytes());
                            words.push(said);
                        }
                        Err(why) => return (refused(why), Vec::new()),
                    }
                }
                let then = DropThen::Attach { names, sizes, text: Some(words.join("\n")), said: drag::EVENT_ATTACHED_WORDS.to_owned() };
                (DragAnswer::Dropped { then }, tail)
            }
            _ => (refused(FIELDS_TAKE_CONTACTS), Vec::new()),
        },
    }
}

/// Contacts dropped on Calendar's grid at `at`: the new event's card at the time the core takes for the drop, with
/// them invited, in their account's calendar where it takes new events (`CalendarRequest::Dropped`). Reads the store
/// only; nothing is made until its Add.
pub(super) async fn on_grid(inner: &Arc<Inner>, carried: &[String], at: &str) -> cera_wire::messages::CalendarAnswer {
    use cera_wire::calendar::{NewSeed, SeedPerson};
    let carried = read(carried);
    let (entries, people) = people(inner, &carried);
    if people.is_empty() {
        let first = entries.first().map(|entry| entry.title(Style::FirstLast)).unwrap_or_default();
        let words = if entries.is_empty() { drag::GRID_TAKES_CONTACTS.to_owned() } else { drag::no_address(&first) };
        return cera_wire::messages::CalendarAnswer::Refused { words, retry: false };
    }
    let zone = super::calendar::zone_shown();
    let spot = if at.len() == 10 {
        at.parse().ok().map(drag::GridAt::Day)
    } else {
        at.get(..16).and_then(|text| text.parse().ok()).map(|at| drag::GridAt::Time(cera_calendar::view::minutes_of(at)))
    };
    let Some(when) = spot.and_then(|spot| drag::dropped_when(spot, &zone)) else {
        return cera_wire::messages::CalendarAnswer::Refused { words: "That time does not read".to_owned(), retry: false };
    };
    let invited = crate::calendar::invitees(people);
    let written = |at: &jiff::Zoned| at.with_time_zone(zone.clone()).strftime("%Y-%m-%dT%H:%M").to_string();
    // The time in the seed, so the card keeps it as the person types: a day alone (`YYYY-MM-DD`) is all day.
    let (start, end) = match &when {
        cera_calendar::recurrence::When::AllDay { first, last } => (first.to_string(), last.to_string()),
        cera_calendar::recurrence::When::Timed { start, end } => (written(start), written(end)),
    };
    let seed = NewSeed {
        account: one_account(&entries),
        people: invited.into_iter().map(|person| SeedPerson { name: person.name, address: person.email }).collect(),
        start: Some(start),
        end: Some(end),
        ..NewSeed::default()
    };
    Box::pin(super::calendar_edit::new_card(inner, "", (false, "", ""), Some(&seed))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whom_names_one_and_counts_more() {
        assert_eq!(whom(&[("Anna Berg ".into(), "anna@example.com".into())]), "Anna Berg");
        assert_eq!(whom(&[(String::new(), "anna@example.com".into())]), "anna@example.com");
        assert_eq!(whom(&[(String::new(), "a@x".into()), (String::new(), "b@x".into())]), "2 contacts");
        assert_eq!(account_of("u1/42"), "u1");
    }
}
