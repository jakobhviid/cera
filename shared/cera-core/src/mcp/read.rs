//! The Read group's answers (ARCHITECTURE.md, "Cera for AI agents", Read): the person's mail, calendars and contacts
//! for the accounts they let an agent see, built here from each account's store, the same on every platform, never
//! from what a window draws. Nothing here writes: reading a message leaves it unread, and no read joins anything.
//!
//! **Answered from the store** (a store change never causes a fetch, and an agent never makes Cera noisier): every
//! tool reads what Cera holds and costs nothing. Two may need Proton, as a person's click would: [`read_message`] for
//! a message whose text the store has not got (the SDK's prefetch, a window's opening and the content index's fill
//! leave most held), and [`read_contact`] for a contact whose card it has not fetched. Each spends its tool's clicks
//! (`Tool::clicks`) from the agents' budget for the account first (`crate::agents::Gate`); spent, the call is refused
//! with when to try again and asks nothing. Offline, it is refused at once.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use jiff::tz::TimeZone;
use jiff::{ToSpan as _, Zoned};
use mail_common::datatypes::LocalMessageId;
use mail_common::models::{Message, MessageBodyMetadata, RawMessageBody};
use mail_core_common::datatypes::LocalLabelId;
use mail_stash::orm::Model as _;
use mail_stash::rusqlite::ToSql;
use serde_json::{Value, json};

use super::accounts::Seen;
use super::{Answer, Tool};
use crate::agents::{Gate, Refused};
use crate::calendar::{CalendarInfo, CalendarKind, EventOccurrence};
use crate::contacts::{Birthday, ContactCard};
use crate::invitations::Answer as Reply;
use crate::mail::{MailError, MessageRow, sdk};
use crate::places::{Kind, Place};

/// The most of a message's text an answer gives; the rest is cut, and the answer says so.
pub const TEXT_LONGEST: usize = 100_000;

/// Runs the Read tool `tool` with `arguments` over the accounts `seen`, spending from `gate` where it must ask Proton.
pub async fn answer(tool: &'static Tool, arguments: &Value, seen: &[Seen], gate: &Mutex<Gate>) -> Answer {
    let result = match tool.name {
        "list_accounts" => Ok(list_accounts(seen)),
        "list_places" => match account(seen, arguments) {
            Ok(seen) => list_places(seen).await,
            Err(refused) => return refused,
        },
        "list_messages" => match account(seen, arguments) {
            Ok(seen) => list_messages(seen, arguments).await,
            Err(refused) => return refused,
        },
        "search_messages" => match accounts(seen, arguments) {
            Ok(named) => search_messages(&named, arguments).await,
            Err(refused) => return refused,
        },
        "read_message" => match account(seen, arguments) {
            Ok(seen) => read_message(tool, seen, arguments, gate).await,
            Err(refused) => return refused,
        },
        "list_calendars" => match account(seen, arguments) {
            Ok(seen) => list_calendars(seen).await,
            Err(refused) => return refused,
        },
        "list_events" => match accounts(seen, arguments) {
            Ok(named) => list_events(&named, arguments).await,
            Err(refused) => return refused,
        },
        "list_contacts" => match account(seen, arguments) {
            Ok(seen) => list_contacts(seen, arguments).await,
            Err(refused) => return refused,
        },
        "read_contact" => match account(seen, arguments) {
            Ok(seen) => read_contact(tool, seen, arguments, gate).await,
            Err(refused) => return refused,
        },
        other => return Answer::failed(format!("{other} is not one of Cera's reading tools.")),
    };
    match result {
        Ok(Ok(value)) => Answer::untrusted(value),
        Ok(Err(refused)) => refused,
        Err(error) => Answer::failed(format!("Cera could not read it: {error}")),
    }
}

/// What a tool gives: its data, or a refusal in words (`Ok(Err(..))`), or the store's error.
type Read = Result<Result<Value, Answer>, MailError>;

/// The account a call names (`account`: its ID, label or address), or the one the agent sees when it names none.
/// An account the agent does not see is answered as one Cera does not have, so an agent cannot tell them apart.
fn account<'a>(seen: &'a [Seen], arguments: &Value) -> Result<&'a Seen, Answer> {
    match arguments.get("account").and_then(Value::as_str).map(str::trim).filter(|named| !named.is_empty()) {
        Some(named) => seen.iter().find(|seen| names(seen, named)).ok_or_else(|| {
            Answer::failed(format!("Cera has no account {named} for this agent: list_accounts names those it may read."))
        }),
        None => match seen {
            [] => Err(none_seen()),
            [one] => Ok(one),
            _ => Err(Answer::failed("Name the account (`account`): this agent sees several, which list_accounts names.")),
        },
    }
}

/// The accounts a call names: the one it names, or every one the agent sees.
fn accounts<'a>(seen: &'a [Seen], arguments: &Value) -> Result<Vec<&'a Seen>, Answer> {
    if arguments.get("account").and_then(Value::as_str).is_some_and(|named| !named.trim().is_empty()) {
        return account(seen, arguments).map(|one| vec![one]);
    }
    if seen.is_empty() {
        return Err(none_seen());
    }
    Ok(seen.iter().collect())
}

fn none_seen() -> Answer {
    Answer::failed("The person has not let this agent see any account. They choose which in Cera's Preferences, AI Agents.")
}

fn names(seen: &Seen, named: &str) -> bool {
    seen.user_id() == named
        || seen.label.eq_ignore_ascii_case(named)
        || seen.address.as_deref().is_some_and(|address| address.eq_ignore_ascii_case(named))
}

/// Spends `tool`'s clicks from `seen`'s budget, or says why not (and spends nothing).
fn spend(gate: &Mutex<Gate>, seen: &Seen, tool: &Tool) -> Result<(), Answer> {
    let mut gate = gate.lock().unwrap_or_else(PoisonError::into_inner);
    gate.spend(seen.user_id(), tool.clicks, Instant::now()).map_err(|refused| {
        Answer::failed(match refused {
            Refused::TryAgainIn(wait) => format!(
                "Cera holds this back: an agent may ask Proton for {} as often as a very active person would, and that is spent for now. Try again in {} s. What Cera holds costs nothing meanwhile.",
                seen.label,
                wait.as_secs().max(1)
            ),
            Refused::TooMuchAtOnce => "This asks Proton for more at once than an agent may.".to_owned(),
        })
    })
}

/// Refused at once when the account is offline: nothing would reach Proton, and the person's own reads come first.
fn offline(seen: &Seen, what: &str) -> Result<(), Answer> {
    if seen.open.offline() {
        return Err(Answer::failed(format!("{} is offline, and Cera does not hold {what}. Try again once it is back.", seen.label)));
    }
    Ok(())
}

fn list_accounts(seen: &[Seen]) -> Result<Value, Answer> {
    if seen.is_empty() {
        return Err(none_seen());
    }
    let accounts: Vec<Value> = seen
        .iter()
        .map(|seen| json!({ "id": seen.user_id(), "label": seen.label, "address": seen.address, "online": !seen.open.offline() }))
        .collect();
    Ok(json!({ "accounts": accounts }))
}

/// A place's kind as the tools name it.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Inbox => "inbox",
        Kind::Drafts => "drafts",
        Kind::Scheduled => "scheduled",
        Kind::Outbox => "outbox",
        Kind::Snoozed => "snoozed",
        Kind::Sent => "sent",
        Kind::Starred => "starred",
        Kind::Spam => "spam",
        Kind::Archive => "archive",
        Kind::Trash => "trash",
        Kind::AllMail => "all-mail",
        Kind::OtherSystem => "other",
        Kind::Folder => "folder",
        Kind::Label => "label",
    }
}

fn place_value(place: &Place) -> Value {
    let mut value = json!({ "id": place.id, "name": place.name, "kind": kind_name(place.kind), "unread": place.count });
    if !place.children.is_empty() {
        value["folders"] = Value::Array(place.children.iter().map(place_value).collect());
    }
    value
}

async fn list_places(seen: &Seen) -> Read {
    let places = seen.open.places().await?;
    Ok(Ok(json!({
        "account": seen.user_id(),
        "system": places.system.iter().map(place_value).collect::<Vec<_>>(),
        "folders": places.folders.iter().map(place_value).collect::<Vec<_>>(),
        "labels": places.labels.iter().map(place_value).collect::<Vec<_>>(),
    })))
}

/// The place `arguments` names in `seen` (an ID or a system folder's name), inbox when it names none.
async fn place_named(seen: &Seen, arguments: &Value) -> Result<Result<u64, Answer>, MailError> {
    let named = match arguments.get("place") {
        None | Some(Value::Null) => "inbox".to_owned(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.trim().to_lowercase(),
        Some(_) => return Ok(Err(Answer::failed("`place` is an id from list_places or a system folder's name."))),
    };
    if let Ok(id) = named.parse::<u64>() {
        return Ok(match seen.open.kind_of(id).await? {
            Some(_) => Ok(id),
            None => Err(Answer::failed(format!("{} has no place {id}: list_places names them.", seen.label))),
        });
    }
    let places = seen.open.places().await?;
    let named = named.replace([' ', '_'], "-");
    Ok(places
        .system
        .iter()
        .find(|place| kind_name(place.kind) == named || place.name.eq_ignore_ascii_case(&named))
        .map(|place| place.id)
        .ok_or_else(|| Answer::failed(format!("{} has no place {named}: list_places names them.", seen.label))))
}

/// A number argument within `least..=most`, `default` when not given.
fn count(arguments: &Value, name: &str, default: usize, most: usize) -> usize {
    arguments.get(name).and_then(Value::as_u64).map_or(default, |given| usize::try_from(given).unwrap_or(most)).clamp(1, most)
}

fn offset(arguments: &Value) -> usize {
    arguments.get("offset").and_then(Value::as_u64).and_then(|given| usize::try_from(given).ok()).unwrap_or(0)
}

fn time(seconds: u64) -> String {
    i64::try_from(seconds).ok().and_then(|seconds| jiff::Timestamp::from_second(seconds).ok()).map(|at| at.to_string()).unwrap_or_default()
}

fn message_value(row: &MessageRow, held: bool) -> Value {
    json!({
        "id": row.id,
        "subject": row.subject,
        "from": { "name": row.from_name, "address": row.from },
        "to": row.to,
        "time": time(row.time),
        "unread": row.unread,
        "starred": row.starred,
        "draft": row.draft,
        "attachments": row.attachments,
        "labels": row.labels.iter().map(|label| label.name.as_str()).collect::<Vec<_>>(),
        "textHeld": held,
    })
}

/// Which of the messages `ids` the store holds the text of: its body and the body's record, as the SDK reads them
/// without asking (`Message::fetch_message_body` finds them in its cache).
async fn texts_held(seen: &Seen, ids: &[u64]) -> Result<HashSet<u64>, MailError> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let listed = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let query = format!(
        "SELECT raw_message_body.message_id FROM raw_message_body \
         JOIN message_bodies ON message_bodies.local_message_id = raw_message_body.message_id \
         WHERE raw_message_body.message_id IN ({listed})"
    );
    let tether = seen.open.context().user_stash().connection();
    let held: Vec<i64> = tether.query_values(query, Vec::new()).await.map_err(sdk)?;
    Ok(held.into_iter().map(i64::unsigned_abs).collect())
}

async fn list_messages(seen: &Seen, arguments: &Value) -> Read {
    let place = match place_named(seen, arguments).await? {
        Ok(place) => place,
        Err(refused) => return Ok(Err(refused)),
    };
    let (limit, offset) = (count(arguments, "limit", 25, 100), offset(arguments));
    let tether = seen.open.context().user_stash().connection();
    let query = "JOIN message_labels ON messages.local_id = message_labels.local_message_id \
                 WHERE message_labels.local_label_id = ? AND messages.deleted = 0 ORDER BY messages.time DESC LIMIT ? OFFSET ?";
    let params: Vec<Box<dyn ToSql + Send>> =
        vec![Box::new(LocalLabelId::from(place)), Box::new(limit as i64), Box::new(i64::try_from(offset).unwrap_or(i64::MAX))];
    let rows: Vec<MessageRow> = Message::find(query, params, &tether).await.map_err(sdk)?.into_iter().map(crate::mail::row).collect();
    let held = texts_held(seen, &rows.iter().map(|row| row.id).collect::<Vec<_>>()).await?;
    let kind = seen.open.kind_of(place).await?.map(kind_name);
    Ok(Ok(json!({
        "account": seen.user_id(),
        "place": { "id": place, "kind": kind },
        "offset": offset,
        "messages": rows.iter().map(|row| message_value(row, held.contains(&row.id))).collect::<Vec<_>>(),
        "note": "What Cera holds of the place, newest first. Opening the place in Cera's Mail window fetches what is newer.",
    })))
}

/// The words a row is found by: those of its subject and its sender, in lower case; an address whole, its domain,
/// and each of its parts.
fn words_of(row: &MessageRow) -> Vec<String> {
    let joining = |letter: char| letter.is_alphanumeric() || matches!(letter, '@' | '.' | '-' | '_' | '+');
    let mut words = Vec::new();
    for text in [row.subject.as_str(), row.from_name.as_str(), row.from.as_str()] {
        for word in text.split(|letter: char| !joining(letter)).map(|word| word.trim_matches(['.', '-', '_', '+'])) {
            if word.is_empty() {
                continue;
            }
            let word = word.to_lowercase();
            if let Some((_, domain)) = word.split_once('@') {
                words.push(domain.to_owned());
            }
            words.extend(word.split(['@', '.', '-', '_', '+']).filter(|part| !part.is_empty()).map(str::to_owned));
            words.push(word);
        }
    }
    words
}

/// Whether every one of `terms` begins a word of `words`.
fn every_term_begins_a_word(terms: &[String], words: &[String]) -> bool {
    !terms.is_empty() && terms.iter().all(|term| words.iter().any(|word| word.starts_with(term.as_str())))
}

fn terms_of(words: &str) -> Vec<String> {
    words.split_whitespace().map(str::to_lowercase).collect()
}

async fn search_messages(named: &[&Seen], arguments: &Value) -> Read {
    let words = arguments.get("words").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
    let terms = terms_of(&words);
    if terms.is_empty() {
        return Ok(Err(Answer::failed("Give the words to search for (`words`).")));
    }
    let limit = count(arguments, "limit", 20, 50);
    let mut found: Vec<(i64, Value)> = Vec::new();
    for seen in named {
        let mut rows: Vec<(MessageRow, &'static str)> = Vec::new();
        for gathered in seen.open.gather(None).await?.messages {
            if every_term_begins_a_word(&terms, &words_of(&gathered.row)) {
                rows.push((gathered.row, "subject or sender"));
            }
        }
        for matched in seen.open.content_matches(&words, limit).await? {
            if !rows.iter().any(|(row, _)| row.id == matched.row.id) {
                rows.push((matched.row, "text"));
            }
        }
        rows.sort_by_key(|(row, _)| std::cmp::Reverse(row.time));
        rows.truncate(limit);
        let held = texts_held(seen, &rows.iter().map(|(row, _)| row.id).collect::<Vec<_>>()).await?;
        for (row, matched) in rows {
            let mut value = message_value(&row, held.contains(&row.id));
            value["account"] = json!(seen.user_id());
            value["matched"] = json!(matched);
            found.push((i64::try_from(row.time).unwrap_or(i64::MAX), value));
        }
    }
    found.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    found.truncate(limit);
    Ok(Ok(json!({
        "words": words,
        "messages": found.into_iter().map(|(_, value)| value).collect::<Vec<_>>(),
        "note": "This computer's messages alone: Proton is not asked. A message's text is searched where Search Message Content is on for its account.",
    })))
}

async fn read_message(tool: &Tool, seen: &Seen, arguments: &Value, gate: &Mutex<Gate>) -> Read {
    let Some(id) = arguments.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
        return Ok(Err(Answer::failed("Give the message's id (`id`), from list_messages or search_messages.")));
    };
    let context = seen.open.context();
    let mut tether = context.user_stash().connection();
    let local = LocalMessageId::from(id);
    let Some(message) = Message::load(local, &tether).await.map_err(sdk)? else {
        return Ok(Err(Answer::failed(format!("{} has no message {id}.", seen.label))));
    };
    let held = RawMessageBody::load(local, &tether).await.map_err(sdk)?.is_some()
        && MessageBodyMetadata::for_message(local, &tether).await.map_err(sdk)?.is_some();
    if !held {
        if let Err(refused) = offline(seen, "this message's text") {
            return Ok(Err(refused));
        }
        if let Err(refused) = spend(gate, seen, tool) {
            return Ok(Err(refused));
        }
        // The body alone, as the SDK's prefetch asks for it: the files and pictures it names are not fetched, as a
        // window opening it would, since an agent reads the text.
        tracing::info!(account = %seen.user_id(), message = id, "an AI agent's read asks Proton for a message's body");
        message.prefetch_message_body(context, &mut tether).await.map_err(sdk)?;
    }
    let people = |list: &mail_common::datatypes::MessageRecipients| -> Vec<Value> {
        crate::mail::people_of([list]).into_iter().map(|person| json!({ "name": person.name, "address": person.address })).collect()
    };
    let (to, cc, bcc) = (people(&message.to_list), people(&message.cc_list), people(&message.bcc_list));
    let row = crate::mail::row(message);
    // From the store now: the body found in the SDK's cache, its files from the body's record.
    let read = seen.open.read(id).await?;
    let files = seen.open.message_files(id).await?;
    let mut text = if read.mime_type.contains("Html") { text_of_html(&read.body) } else { read.body.trim().to_owned() };
    let cut = text.chars().count() > TEXT_LONGEST;
    if cut {
        text = text.chars().take(TEXT_LONGEST).collect();
    }
    Ok(Ok(json!({
        "account": seen.user_id(),
        "id": id,
        "subject": row.subject,
        "from": { "name": row.from_name, "address": row.from },
        "to": to,
        "cc": cc,
        "bcc": bcc,
        "time": time(row.time),
        "unread": row.unread,
        "starred": row.starred,
        "draft": row.draft,
        "labels": row.labels.iter().map(|label| label.name.as_str()).collect::<Vec<_>>(),
        "files": files.iter().filter(|file| !file.inline).map(|file| json!({ "name": file.name, "size": file.size, "type": file.mime })).collect::<Vec<_>>(),
        "text": text,
        "textCut": cut,
        "askedProton": !held,
    })))
}

fn calendar_kind(kind: CalendarKind) -> &'static str {
    match kind {
        CalendarKind::Mine => "mine",
        CalendarKind::Shared => "shared",
        CalendarKind::Subscribed => "subscribed",
        CalendarKind::Holidays => "holidays",
    }
}

fn calendar_value(calendar: &CalendarInfo) -> Value {
    json!({
        "id": calendar.id,
        "name": calendar.name,
        "colour": calendar.color,
        "kind": calendar_kind(calendar.kind),
        "owner": calendar.owner,
        "address": calendar.email,
        "description": calendar.description,
        "writable": calendar.writable,
    })
}

async fn list_calendars(seen: &Seen) -> Read {
    let calendars = seen.open.listed_calendars().await?.unwrap_or_default();
    Ok(Ok(json!({
        "account": seen.user_id(),
        "calendars": calendars.iter().map(calendar_value).collect::<Vec<_>>(),
    })))
}

fn reply_name(answer: Option<Reply>) -> Value {
    match answer {
        Some(Reply::Yes) => json!("yes"),
        Some(Reply::Maybe) => json!("maybe"),
        Some(Reply::No) => json!("no"),
        None => Value::Null,
    }
}

fn event_value(found: &EventOccurrence, calendar: Option<&CalendarInfo>, zone: &TimeZone) -> Value {
    let (start, end, all_day) = match &found.occurrence.when {
        cera_calendar::recurrence::When::Timed { start, end } => {
            let shown = |at: &Zoned| at.with_time_zone(zone.clone()).strftime("%Y-%m-%dT%H:%M:%S%:z").to_string();
            (shown(start), shown(end), false)
        }
        cera_calendar::recurrence::When::AllDay { first, last } => (first.to_string(), last.to_string(), true),
    };
    json!({
        "calendar": { "id": found.calendar_id, "name": calendar.map(|calendar| calendar.name.as_str()) },
        "event": found.event_id,
        "title": found.summary,
        "start": start,
        "end": end,
        "allDay": all_day,
        "place": found.location,
        "notes": found.description,
        "repeats": found.recurring,
        "cancelled": found.cancelled,
        "organizer": found.organizer.as_ref().map(|person| json!({ "name": person.name, "address": person.email })),
        "attendees": found.attendees.iter().map(|attendee| json!({
            "name": attendee.person.name,
            "address": attendee.person.email,
            "answer": reply_name(attendee.answer),
        })).collect::<Vec<_>>(),
        "myAnswer": found.invited.map(|invited| reply_name(invited.answer)),
        "link": found.link,
    })
}

async fn list_events(named: &[&Seen], arguments: &Value) -> Read {
    let zone = TimeZone::system();
    let day = match arguments.get("from").and_then(Value::as_str).map(str::trim).filter(|day| !day.is_empty()) {
        Some(day) => match day.parse::<jiff::civil::Date>() {
            Ok(day) => day,
            Err(_) => return Ok(Err(Answer::failed("`from` is a day, as YYYY-MM-DD."))),
        },
        None => Zoned::now().with_time_zone(zone.clone()).date(),
    };
    let days = count(arguments, "days", 7, 62);
    let from = day.to_zoned(zone.clone()).map_err(sdk)?;
    let to = from.checked_add((days as i64).days()).map_err(sdk)?;
    let mut events: Vec<(cera_calendar::recurrence::Moment, Value)> = Vec::new();
    for seen in named {
        let calendars = seen.open.listed_calendars().await?.unwrap_or_default();
        for found in seen.open.held_period(&calendars, &from, &to).await? {
            let calendar = calendars.iter().find(|calendar| calendar.id == found.calendar_id);
            let mut value = event_value(&found, calendar, &zone);
            value["account"] = json!(seen.user_id());
            events.push((found.occurrence.moment, value));
        }
    }
    events.sort_by_key(|(moment, _)| *moment);
    Ok(Ok(json!({
        "from": day.to_string(),
        "days": days,
        "timeZone": zone.iana_name(),
        "events": events.into_iter().map(|(_, value)| value).collect::<Vec<_>>(),
        "note": "What Cera holds: each account's calendars are filled in the background, the weeks around today first.",
    })))
}

async fn list_contacts(seen: &Seen, arguments: &Value) -> Read {
    let terms = terms_of(arguments.get("words").and_then(Value::as_str).unwrap_or_default());
    let (limit, offset) = (count(arguments, "limit", 50, 200), offset(arguments));
    let contacts: Vec<Value> = seen
        .open
        .contacts()
        .await?
        .into_iter()
        .filter(|contact| {
            if terms.is_empty() {
                return true;
            }
            let mut words: Vec<String> = contact.name.split_whitespace().map(str::to_lowercase).collect();
            for email in &contact.emails {
                words.push(email.to_lowercase());
                words.extend(email.split(['@', '.']).map(str::to_lowercase));
            }
            every_term_begins_a_word(&terms, &words)
        })
        .skip(offset)
        .take(limit)
        .map(|contact| json!({ "id": contact.id, "name": contact.name, "addresses": contact.emails }))
        .collect();
    Ok(Ok(json!({ "account": seen.user_id(), "offset": offset, "contacts": contacts })))
}

fn card_value(card: &ContactCard) -> Value {
    json!({
        "id": card.id,
        "name": card.name,
        "addresses": card.emails,
        "phones": card.phones,
        "postalAddresses": card.addresses.iter().map(|address| json!({
            "street": address.street,
            "postalCode": address.postal_code,
            "city": address.city,
            "region": address.region,
            "country": address.country,
        })).collect::<Vec<_>>(),
        "birthday": card.birthday.as_ref().map(|birthday| match birthday {
            Birthday::Date { year: Some(year), month, day } => format!("{year:04}-{month:02}-{day:02}"),
            Birthday::Date { year: None, month, day } => format!("--{month:02}-{day:02}"),
            Birthday::Text(text) => text.clone(),
        }),
        "namePrefix": card.name_parts.prefix,
        "nameSuffix": card.name_parts.suffix,
        "jobTitles": card.titles,
        "roles": card.roles,
        "organizations": card.organizations.iter().map(|organization| json!({
            "name": organization.name,
            "department": organization.department,
        })).collect::<Vec<_>>(),
        "notes": card.notes,
        "nicknames": card.nicknames,
        "websites": card.websites,
        "hasPicture": card.picture.is_some(),
    })
}

async fn read_contact(tool: &Tool, seen: &Seen, arguments: &Value, gate: &Mutex<Gate>) -> Read {
    let Some(id) = arguments.get("id").and_then(Value::as_u64).filter(|id| *id > 0) else {
        return Ok(Err(Answer::failed("Give the contact's id (`id`), from list_contacts.")));
    };
    if !seen.open.contacts().await?.iter().any(|contact| contact.id == id) {
        return Ok(Err(Answer::failed(format!("{} has no contact {id}.", seen.label))));
    }
    let (read, asked) = match seen.open.stored_contact(id).await? {
        Some(read) => (read, false),
        None => {
            if let Err(refused) = offline(seen, "this contact's card") {
                return Ok(Err(refused));
            }
            if let Err(refused) = spend(gate, seen, tool) {
                return Ok(Err(refused));
            }
            tracing::info!(account = %seen.user_id(), contact = id, "an AI agent's read asks Proton for a contact's card");
            (seen.open.read_contact(id).await?, true)
        }
    };
    let mut value = card_value(&read.card);
    value["account"] = json!(seen.user_id());
    value["complete"] = json!(read.is_complete());
    value["problems"] = json!(read.problems.iter().map(|problem| problem.line()).collect::<Vec<_>>());
    value["askedProton"] = json!(asked);
    Ok(Ok(value))
}

/// The words of an HTML body, as a person reads them: a line for each block (a paragraph, a line break, a list's
/// item, a row), spaces run together, nothing of scripts, styles or the head, and no link's address.
pub fn text_of_html(html: &str) -> String {
    use kuchikiki::iter::NodeEdge;
    use kuchikiki::traits::TendrilSink as _;

    const BLOCKS: &[&str] = &[
        "p", "div", "li", "tr", "table", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "section",
        "article", "header", "footer", "hr", "dl", "dt", "dd",
    ];
    const UNREAD: &[&str] = &["script", "style", "head", "title", "template", "noscript"];

    fn end_line(out: &mut String) {
        while out.ends_with(' ') {
            out.pop();
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }

    let document = kuchikiki::parse_html().one(html);
    let mut out = String::new();
    let mut unread = 0usize;
    for edge in document.traverse() {
        match edge {
            NodeEdge::Start(node) => {
                if let Some(element) = node.as_element() {
                    let name = element.name.local.as_ref();
                    if UNREAD.contains(&name) {
                        unread += 1;
                    } else if unread == 0 && name == "br" {
                        while out.ends_with(' ') {
                            out.pop();
                        }
                        out.push('\n');
                    } else if unread == 0 && BLOCKS.contains(&name) {
                        end_line(&mut out);
                        if name == "li" {
                            out.push_str("- ");
                        }
                    }
                } else if unread == 0
                    && let Some(text) = node.as_text()
                {
                    // Spaces run together into one, none at a line's start; an inline element's words join those
                    // beside them as the text has it.
                    let mut space = false;
                    for letter in text.borrow().chars() {
                        if letter.is_whitespace() {
                            space = true;
                            continue;
                        }
                        if space && !out.is_empty() && !out.ends_with([' ', '\n']) {
                            out.push(' ');
                        }
                        space = false;
                        out.push(letter);
                    }
                    if space && !out.is_empty() && !out.ends_with([' ', '\n']) {
                        out.push(' ');
                    }
                }
            }
            NodeEdge::End(node) => {
                if let Some(element) = node.as_element() {
                    let name = element.name.local.as_ref();
                    if UNREAD.contains(&name) {
                        unread = unread.saturating_sub(1);
                    } else if unread == 0 && BLOCKS.contains(&name) {
                        end_line(&mut out);
                    }
                }
            }
        }
    }
    // Each line without spaces at its end, and no more than one empty line together.
    let mut tidy = String::new();
    let mut empty = 0;
    for line in out.lines().map(str::trim_end) {
        if line.trim().is_empty() {
            empty += 1;
            if empty > 1 {
                continue;
            }
        } else {
            empty = 0;
        }
        tidy.push_str(line);
        tidy.push('\n');
    }
    tidy.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_reads_as_its_words_a_line_a_block() {
        let html = "<html><head><title>T</title><style>p{color:red}</style></head><body>\
                    <p>Hello   <b>Anna</b>,</p><p>See <a href=\"https://example.com/x\">the plan</a>.</p>\
                    <ul><li>one</li><li>two</li></ul>Line<br>break<script>alert(1)</script></body></html>";
        assert_eq!(text_of_html(html), "Hello Anna,\nSee the plan.\n- one\n- two\nLine\nbreak");
        assert_eq!(text_of_html("<div>a</div><div></div><div></div><div>b</div>"), "a\nb");
        assert_eq!(text_of_html("plain words"), "plain words");
        assert_eq!(text_of_html("<p>in<i>side</i> word</p>"), "inside word");
    }

    #[test]
    fn a_search_finds_every_word_at_a_words_start() {
        let row = MessageRow {
            trashed: false,
            id: 1,
            conversation: false,
            from: "anna.berg@example.com".into(),
            from_name: "Anna Berg".into(),
            to: String::new(),
            subject: "Q3 budget, final".into(),
            time: 0,
            unread: false,
            messages: 1,
            starred: false,
            attachments: false,
            size: 0,
            draft: false,
            recipients: Vec::new(),
            labels: Vec::new(),
            senders: Vec::new(),
            addressees: Vec::new(),
        };
        let words = words_of(&row);
        assert!(every_term_begins_a_word(&terms_of("budg anna"), &words));
        assert!(every_term_begins_a_word(&terms_of("example.com"), &words));
        assert!(every_term_begins_a_word(&terms_of("berg final"), &words));
        assert!(every_term_begins_a_word(&terms_of("anna.berg@example.com"), &words));
        assert!(!every_term_begins_a_word(&terms_of("udget"), &words));
        assert!(!every_term_begins_a_word(&terms_of(""), &words));
    }

    #[test]
    fn counts_stay_within_their_bounds() {
        assert_eq!(count(&json!({}), "limit", 25, 100), 25);
        assert_eq!(count(&json!({"limit": 0}), "limit", 25, 100), 1);
        assert_eq!(count(&json!({"limit": 1000}), "limit", 25, 100), 100);
        assert_eq!(offset(&json!({"offset": 5})), 5);
        assert_eq!(time(1_700_000_000), "2023-11-14T22:13:20Z");
    }
}
