//! The calendar's store (ARCHITECTURE.md, "Calendar"): the events of the ranges a view asked for, as Proton gave
//! them, kept current from each calendar's change log, in Cera's tables in the account's own store, so they are
//! encrypted with the mail and go with the account.
//!
//! Events are kept in Proton's form, their parts still sealed, and opened when a view reads them, as the web
//! calendar keeps them. A change in the log carries an event's times without its parts (`CalendarEventWithoutBlob`),
//! so the event is kept by its times and fetched again, by itself, when a view reads it, as the web calendar does.

use mail_stash::rusqlite::ToSql;
use mail_stash::stash::{StashError, Tether};
use serde_json::Value;

use crate::mail::{MailError, sdk};

/// The table of kept events, which a window's watch follows (`poll`).
pub(crate) const EVENTS: &str = "cera_calendar_events";

/// The table of events marked with a refused change, which the watch follows too.
pub(crate) const REFUSED: &str = "cera_calendar_refused";

/// The table of events with a change on its way to Proton (shown ahead of Proton's answer), which the watch follows
/// too, so a window draws the mark as it comes and goes.
pub(crate) const SENDING: &str = "cera_calendar_sending";

/// This run of Cera, which a change on its way is marked by: a mark left by a run that ended before Proton answered
/// (a crash, a quit) is not this run's, so it is never shown and goes with the next mark.
static RUN: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| hex::encode(mail_crypto_inbox::proton_crypto::generate_secure_random_bytes::<8>()));

/// The table of the calendars' list as last fetched, which the system's calendar follows for names and colours.
pub(crate) const LIST: &str = "cera_calendar_list";

/// The end of a repeating event's span: it may touch any range from its start on.
const OPEN_END: i64 = i64::MAX;

/// Makes the calendar's tables in the account's store, if they are not there yet.
pub(crate) async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_events (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 start INTEGER NOT NULL, end INTEGER NOT NULL, modified INTEGER NOT NULL, raw TEXT, \
                 PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_ranges (calendar_id TEXT NOT NULL, start INTEGER NOT NULL, \
                 end INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_since (calendar_id TEXT PRIMARY KEY, since TEXT NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_whole (calendar_id TEXT PRIMARY KEY, total INTEGER NOT NULL, \
                 whole INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_alarms (calendar_id TEXT NOT NULL, alarm_id TEXT NOT NULL, \
                 event_id TEXT NOT NULL, fires INTEGER NOT NULL, event_start INTEGER, alarm_trigger TEXT NOT NULL, \
                 PRIMARY KEY (calendar_id, alarm_id))",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_alarm_windows (calendar_id TEXT PRIMARY KEY, \
                 start INTEGER NOT NULL, end INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_bootstraps (calendar_id TEXT PRIMARY KEY, bootstrap TEXT NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute("CREATE TABLE IF NOT EXISTS cera_calendar_list (id INTEGER PRIMARY KEY CHECK (id = 0), list TEXT NOT NULL)", vec![])
                .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_outbox (seq INTEGER PRIMARY KEY AUTOINCREMENT, \
                 calendar_id TEXT NOT NULL, items TEXT NOT NULL, ahead TEXT NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_pending (pending_id TEXT PRIMARY KEY, calendar_id TEXT NOT NULL, \
                 real_id TEXT)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_refusals (seq INTEGER PRIMARY KEY AUTOINCREMENT, refusal TEXT NOT NULL)",
                vec![],
            )
            .await?;
            // The events a refused change was undone on, each marked with why until the person dismisses it or
            // changes the event again.
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_refused (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 why TEXT NOT NULL, PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            // The events with a change on its way to Proton, each counted by the changes on their way, by this run.
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_sending (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 run TEXT NOT NULL, count INTEGER NOT NULL, PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            // Each kept event's UID, from its whole event or the change log's times, so the events of one UID are
            // found with no request, one the store holds only by its times among them (`calendar::from_system`).
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_uids (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 uid TEXT NOT NULL, PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            // An invitation's copy as the store held it before an update from its organiser changed what it says,
            // kept until the person answers, so the card can say what changed with no request (`was_of`).
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_calendar_was (calendar_id TEXT NOT NULL, event_id TEXT NOT NULL, \
                 raw TEXT NOT NULL, PRIMARY KEY (calendar_id, event_id))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// An invitation the person did not organise, with people on it: only such a copy is kept as it was.
fn is_invitation(event: &Value) -> bool {
    event["IsOrganizer"].as_u64() == Some(0) && event["Attendees"].as_array().is_some_and(|attendees| !attendees.is_empty())
}

/// Whether the organiser's parts of the event (what it says, and when) differ between two of Proton's copies of it:
/// someone's answer changes neither.
fn says_otherwise(before: &Value, after: &Value) -> bool {
    let parts = |event: &Value| event["SharedEvents"].as_array().map(|parts| parts.iter().map(|part| part["Data"].clone()).collect::<Vec<_>>());
    before["StartTime"] != after["StartTime"] || before["EndTime"] != after["EndTime"] || parts(before) != parts(after)
}

/// Keeps the invitation `id`'s copy as the store held it, before `after` (none: its new parts are yet to be fetched)
/// replaces it, where the organiser's update changed it; and lets an earlier copy go once Proton's copy says what it
/// said again.
async fn remember_was(tx: &mail_stash::stash::WriteTx<'_>, calendar: &str, id: &str, after: Option<&Value>) -> Result<(), StashError> {
    let key = || params(vec![Box::new(calendar.to_owned()), Box::new(id.to_owned())]);
    let held: Option<String> =
        tx.query_value_opt("SELECT raw AS value FROM cera_calendar_events WHERE calendar_id = ? AND event_id = ? AND raw IS NOT NULL", key()).await?;
    let was: Option<String> = tx.query_value_opt("SELECT raw AS value FROM cera_calendar_was WHERE calendar_id = ? AND event_id = ?", key()).await?;
    let parse = |raw: Option<String>| raw.and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    let (held, was) = (parse(held), parse(was));
    if let (Some(was), Some(after)) = (&was, after)
        && !says_otherwise(was, after)
    {
        tx.execute("DELETE FROM cera_calendar_was WHERE calendar_id = ? AND event_id = ?", key()).await?;
        return Ok(());
    }
    let Some(held) = held.filter(|held| was.is_none() && is_invitation(held)) else { return Ok(()) };
    if after.is_none_or(|after| says_otherwise(&held, after)) {
        tx.execute(
            "INSERT INTO cera_calendar_was (calendar_id, event_id, raw) VALUES (?, ?, ?) ON CONFLICT (calendar_id, event_id) DO NOTHING",
            params(vec![Box::new(calendar.to_owned()), Box::new(id.to_owned()), Box::new(held.to_string())]),
        )
        .await?;
    }
    Ok(())
}

/// The invitation `event_id`'s copy as it was before its organiser's last update, kept until the person answers.
pub(crate) async fn was_of(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<Option<Value>, MailError> {
    tables(tether).await?;
    let raw = tether
        .query_value_opt::<String>(
            "SELECT raw AS value FROM cera_calendar_was WHERE calendar_id = ? AND event_id = ?",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(event_id.to_owned())]),
        )
        .await
        .map_err(sdk)?;
    Ok(raw.and_then(|raw| serde_json::from_str(&raw).ok()))
}

/// Lets the invitation's earlier copy go: the person has answered what it says now.
pub(crate) async fn forget_was(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let key = (calendar_id.to_owned(), event_id.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id) = key;
            tx.execute("DELETE FROM cera_calendar_was WHERE calendar_id = ? AND event_id = ?", params(vec![Box::new(calendar), Box::new(id)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// An event's place in time from Proton's fields for it: from its start to its end, or on with no end for a
/// series. `None` for something that is not an event.
fn span(event: &Value) -> Option<(i64, i64)> {
    let start = event["StartTime"].as_i64()?;
    let end = event["EndTime"].as_i64().unwrap_or(start).max(start);
    let repeats = event["RRule"].as_str().is_some_and(|rule| !rule.is_empty());
    Some((start, if repeats { OPEN_END } else { end }))
}

fn params(values: Vec<Box<dyn ToSql + Send>>) -> Vec<Box<dyn ToSql + Send>> {
    values
}

/// The parts of `from` to `to` (seconds) the ranges fetched for `calendar_id` do not hold, in order: what must be
/// asked of Proton, so a range reaching a little past what is kept asks for that little alone.
pub(crate) async fn missing(tether: &mut Tether, calendar_id: &str, from: i64, to: i64) -> Result<Vec<(i64, i64)>, MailError> {
    tables(tether).await?;
    Ok(gaps(&ranges(tether, calendar_id).await?, from, to))
}

/// The ranges fetched for `calendar_id`, joined where they touch, in order: what a search of what is kept covers.
pub(crate) async fn covered(tether: &mut Tether, calendar_id: &str) -> Result<Vec<(i64, i64)>, MailError> {
    tables(tether).await?;
    let mut joined: Vec<(i64, i64)> = Vec::new();
    for (start, end) in ranges(tether, calendar_id).await? {
        match joined.last_mut() {
            Some((_, last)) if start <= *last => *last = (*last).max(end),
            _ => joined.push((start, end)),
        }
    }
    Ok(joined)
}

/// The parts of `from` to `to` that none of `ranges` (in order of their start) holds.
fn gaps(ranges: &[(i64, i64)], from: i64, to: i64) -> Vec<(i64, i64)> {
    let mut found = Vec::new();
    let mut at = from;
    for &(start, end) in ranges {
        if end <= at {
            continue;
        }
        if start >= to {
            break;
        }
        if start > at {
            found.push((at, start));
        }
        at = at.max(end);
        if at >= to {
            break;
        }
    }
    if at < to {
        found.push((at, to));
    }
    found
}

async fn ranges(tether: &Tether, calendar_id: &str) -> Result<Vec<(i64, i64)>, MailError> {
    tether
        .do_query(
            "SELECT start, end FROM cera_calendar_ranges WHERE calendar_id = ? ORDER BY start",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(start), Ok(end)) = (row.get::<_, i64>(0), row.get::<_, i64>(1)) {
                        found.push((start, end));
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Keeps the events Proton gave for `from` to `to` in `calendar_id`, and the range as fetched, joined with the
/// ranges it overlaps or touches.
pub(crate) async fn keep_range(
    tether: &mut Tether,
    calendar_id: &str,
    from: i64,
    to: i64,
    events: &[Value],
) -> Result<(), MailError> {
    tables(tether).await?;
    let mut joined = (from, to);
    let mut kept = Vec::new();
    for (start, end) in ranges(tether, calendar_id).await? {
        if start <= joined.1 && joined.0 <= end {
            joined = (joined.0.min(start), joined.1.max(end));
        } else {
            kept.push((start, end));
        }
    }
    let rows: Vec<(String, i64, i64, i64, String)> = events
        .iter()
        .filter_map(|event| {
            let (start, end) = span(event)?;
            let id = event["ID"].as_str()?.to_owned();
            Some((id, start, end, event["ModifyTime"].as_i64().unwrap_or(0), event.to_string()))
        })
        .collect();
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for (id, start, end, modified, raw) in rows {
                tx.execute(
                    "INSERT INTO cera_calendar_events (calendar_id, event_id, start, end, modified, raw) \
                     VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (calendar_id, event_id) DO UPDATE SET \
                     start = excluded.start, end = excluded.end, modified = excluded.modified, raw = excluded.raw",
                    params(vec![
                        Box::new(calendar.clone()),
                        Box::new(id),
                        Box::new(start),
                        Box::new(end),
                        Box::new(modified),
                        Box::new(raw),
                    ]),
                )
                .await?;
            }
            tx.execute("DELETE FROM cera_calendar_ranges WHERE calendar_id = ?", params(vec![Box::new(calendar.clone())]))
                .await?;
            for (start, end) in kept.into_iter().chain([joined]) {
                tx.execute(
                    "INSERT INTO cera_calendar_ranges (calendar_id, start, end) VALUES (?, ?, ?)",
                    params(vec![Box::new(calendar.clone()), Box::new(start), Box::new(end)]),
                )
                .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The events kept in `calendar_id` that may touch `from` to `to`: each ID with Proton's event, or `None` when only
/// its times are known and it must be fetched again.
pub(crate) async fn events(
    tether: &mut Tether,
    calendar_id: &str,
    from: i64,
    to: i64,
) -> Result<Vec<(String, Option<Value>)>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT event_id, raw FROM cera_calendar_events WHERE calendar_id = ? AND start <= ? AND end >= ? \
             ORDER BY start, event_id",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(to), Box::new(from)]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let Ok(id) = row.get::<_, String>(0) else { continue };
                    let raw = row.get::<_, Option<String>>(1).ok().flatten();
                    found.push((id, raw.and_then(|raw| serde_json::from_str(&raw).ok())));
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// The events of `calendar_id` the store holds only by their times (a change log brought them, not yet fetched whole)
/// that are not over by `from` and start by `to`: each ID with its start, in the order they start.
pub(crate) async fn by_times_only(tether: &mut Tether, calendar_id: &str, from: i64, to: i64) -> Result<Vec<(String, i64)>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT event_id, start FROM cera_calendar_events WHERE calendar_id = ? AND raw IS NULL AND end >= ? AND start <= ? \
             ORDER BY start, event_id",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(from), Box::new(to)]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(id), Ok(start)) = (row.get::<_, String>(0), row.get::<_, i64>(1)) else { continue };
                    found.push((id, start));
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Keeps Proton's whole event (its parts with it), as a fetch or Proton's answer to a change gives it.
pub(crate) async fn keep_event(tether: &mut Tether, calendar_id: &str, event: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let (Some((start, end)), Some(id)) = (span(event), event["ID"].as_str()) else { return Ok(()) };
    let row = (calendar_id.to_owned(), id.to_owned(), event["ModifyTime"].as_i64().unwrap_or(0), event.to_string());
    let uid = event["UID"].as_str().map(str::to_owned);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id, modified, raw) = row;
            remember_was(tx, &calendar, &id, Some(event)).await?;
            tx.execute(
                "INSERT INTO cera_calendar_events (calendar_id, event_id, start, end, modified, raw) \
                 VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (calendar_id, event_id) DO UPDATE SET \
                 start = excluded.start, end = excluded.end, modified = excluded.modified, raw = excluded.raw",
                params(vec![Box::new(calendar.clone()), Box::new(id.clone()), Box::new(start), Box::new(end), Box::new(modified), Box::new(raw)]),
            )
            .await?;
            keep_uid(tx, calendar, id, uid).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Keeps an event's new times from the change log, its parts to be fetched again; an event kept already as new as
/// the change (Cera's own change, kept from Proton's answer) stays as it is.
pub(crate) async fn keep_times(tether: &mut Tether, calendar_id: &str, event: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let (Some((start, end)), Some(id)) = (span(event), event["ID"].as_str()) else { return Ok(()) };
    let row = (calendar_id.to_owned(), id.to_owned(), event["ModifyTime"].as_i64().unwrap_or(0));
    let uid = event["UID"].as_str().map(str::to_owned);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id, modified) = row;
            // Its parts are fetched again: the copy held is kept first, should the organiser have changed it.
            let newer: Option<i64> = tx
                .query_value_opt(
                    "SELECT modified AS value FROM cera_calendar_events WHERE calendar_id = ? AND event_id = ? AND raw IS NOT NULL AND modified < ?",
                    params(vec![Box::new(calendar.clone()), Box::new(id.clone()), Box::new(modified)]),
                )
                .await?;
            if newer.is_some() {
                remember_was(tx, &calendar, &id, None).await?;
            }
            tx.execute(
                "INSERT INTO cera_calendar_events (calendar_id, event_id, start, end, modified, raw) \
                 VALUES (?, ?, ?, ?, ?, NULL) ON CONFLICT (calendar_id, event_id) DO UPDATE SET \
                 start = excluded.start, end = excluded.end, modified = excluded.modified, raw = NULL \
                 WHERE cera_calendar_events.raw IS NULL OR cera_calendar_events.modified < excluded.modified",
                params(vec![Box::new(calendar.clone()), Box::new(id.clone()), Box::new(start), Box::new(end), Box::new(modified)]),
            )
            .await?;
            keep_uid(tx, calendar, id, uid).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Keeps the UID `uid` of the event `id`, when Proton gave it.
async fn keep_uid(tx: &mail_stash::stash::WriteTx<'_>, calendar: String, id: String, uid: Option<String>) -> Result<(), StashError> {
    let Some(uid) = uid else { return Ok(()) };
    tx.execute(
        "INSERT INTO cera_calendar_uids (calendar_id, event_id, uid) VALUES (?, ?, ?) \
         ON CONFLICT (calendar_id, event_id) DO UPDATE SET uid = excluded.uid",
        params(vec![Box::new(calendar), Box::new(id), Box::new(uid)]),
    )
    .await?;
    Ok(())
}

/// Forgets an event Proton deleted, and its reminders: Proton's change log does not delete those with it.
pub(crate) async fn forget_event(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let key = (calendar_id.to_owned(), event_id.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id) = key;
            for table in ["cera_calendar_events", "cera_calendar_alarms", "cera_calendar_uids", "cera_calendar_was"] {
                tx.execute(
                    format!("DELETE FROM {table} WHERE calendar_id = ? AND event_id = ?"),
                    params(vec![Box::new(calendar.clone()), Box::new(id.clone())]),
                )
                .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Forgets what is kept of `calendar_id`, its events, ranges and place in the change log, so its ranges are
/// fetched again: Proton said it cannot tell what changed, or Cera could not keep up. Its bootstrap stays: it
/// changes with the calendar's keys alone.
pub(crate) async fn forget_calendar(tether: &mut Tether, calendar_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for table in
                [
                "cera_calendar_events",
                "cera_calendar_ranges",
                "cera_calendar_since",
                "cera_calendar_alarms",
                "cera_calendar_alarm_windows",
                "cera_calendar_whole",
                "cera_calendar_uids",
                "cera_calendar_was",
            ]
            {
                tx.execute(format!("DELETE FROM {table} WHERE calendar_id = ?"), params(vec![Box::new(calendar.clone())]))
                    .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Where in `calendar_id`'s change log to ask from next.
pub(crate) async fn since(tether: &mut Tether, calendar_id: &str) -> Result<Option<String>, MailError> {
    tables(tether).await?;
    tether
        .query_value_opt::<String>(
            "SELECT since AS value FROM cera_calendar_since WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
        )
        .await
        .map_err(sdk)
}

pub(crate) async fn keep_since(tether: &mut Tether, calendar_id: &str, since: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (calendar_id.to_owned(), since.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, since) = row;
            tx.execute(
                "INSERT INTO cera_calendar_since (calendar_id, since) VALUES (?, ?) \
                 ON CONFLICT (calendar_id) DO UPDATE SET since = excluded.since",
                params(vec![Box::new(calendar), Box::new(since)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// One reminder as kept: Proton's alarm, which its server worked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptAlarm {
    pub alarm_id: String,
    pub event_id: String,
    /// When it fires, in seconds.
    pub fires: i64,
    /// When the occurrence it is for starts, as Proton gives it (`EventOccurrence`).
    pub event_start: Option<i64>,
    pub trigger: String,
}

fn alarm_row(alarm: &Value) -> Option<KeptAlarm> {
    Some(KeptAlarm {
        alarm_id: alarm["ID"].as_str()?.to_owned(),
        event_id: alarm["EventID"].as_str()?.to_owned(),
        fires: alarm["Occurrence"].as_i64()?,
        event_start: alarm["EventOccurrence"].as_i64(),
        trigger: alarm["Trigger"].as_str().unwrap_or_default().to_owned(),
    })
}

/// The span of time whose alarms are kept for `calendar_id`, if any.
pub(crate) async fn alarm_window(tether: &mut Tether, calendar_id: &str) -> Result<Option<(i64, i64)>, MailError> {
    tables(tether).await?;
    let found = tether
        .do_query(
            "SELECT start, end FROM cera_calendar_alarm_windows WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| match rows.next() {
                Ok(Some(row)) => row.get::<_, i64>(0).ok().zip(row.get::<_, i64>(1).ok()),
                _ => None,
            },
        )
        .await
        .map_err(sdk)?;
    Ok(found)
}

/// Keeps the alarms Proton gave for `from` to `to` in `calendar_id`, in place of those kept from `from` on. Those
/// that fired in the day before stay, so a reminder shown is not taken away by the next fetch (`cera_core::notify`).
pub(crate) async fn keep_alarms(
    tether: &mut Tether,
    calendar_id: &str,
    from: i64,
    to: i64,
    alarms: &[Value],
) -> Result<(), MailError> {
    tables(tether).await?;
    let rows: Vec<KeptAlarm> = alarms.iter().filter_map(alarm_row).collect();
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "DELETE FROM cera_calendar_alarms WHERE calendar_id = ? AND (fires >= ? OR fires < ?)",
                params(vec![Box::new(calendar.clone()), Box::new(from), Box::new(from - 24 * 3600)]),
            )
            .await?;
            for row in rows {
                tx.execute(
                    "INSERT OR REPLACE INTO cera_calendar_alarms \
                     (calendar_id, alarm_id, event_id, fires, event_start, alarm_trigger) VALUES (?, ?, ?, ?, ?, ?)",
                    params(vec![
                        Box::new(calendar.clone()),
                        Box::new(row.alarm_id),
                        Box::new(row.event_id),
                        Box::new(row.fires),
                        Box::new(row.event_start),
                        Box::new(row.trigger),
                    ]),
                )
                .await?;
            }
            tx.execute(
                "INSERT INTO cera_calendar_alarm_windows (calendar_id, start, end) VALUES (?, ?, ?) \
                 ON CONFLICT (calendar_id) DO UPDATE SET start = excluded.start, end = excluded.end",
                params(vec![Box::new(calendar.clone()), Box::new(from), Box::new(to)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Keeps one alarm from the change log, if it fires within the kept window (as the web calendar keeps them).
pub(crate) async fn keep_alarm(tether: &mut Tether, calendar_id: &str, alarm: &Value) -> Result<(), MailError> {
    let Some(row) = alarm_row(alarm) else { return Ok(()) };
    let Some((_, end)) = alarm_window(tether, calendar_id).await? else { return Ok(()) };
    if row.fires > end {
        return Ok(());
    }
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "INSERT OR REPLACE INTO cera_calendar_alarms \
                 (calendar_id, alarm_id, event_id, fires, event_start, alarm_trigger) VALUES (?, ?, ?, ?, ?, ?)",
                params(vec![
                    Box::new(calendar),
                    Box::new(row.alarm_id),
                    Box::new(row.event_id),
                    Box::new(row.fires),
                    Box::new(row.event_start),
                    Box::new(row.trigger),
                ]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

pub(crate) async fn forget_alarm(tether: &mut Tether, calendar_id: &str, alarm_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let key = (calendar_id.to_owned(), alarm_id.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id) = key;
            tx.execute(
                "DELETE FROM cera_calendar_alarms WHERE calendar_id = ? AND alarm_id = ?",
                params(vec![Box::new(calendar), Box::new(id)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The kept alarms of `calendar_id` firing from `from` to `to` (seconds), soonest first.
pub(crate) async fn alarms_between(
    tether: &mut Tether,
    calendar_id: &str,
    from: i64,
    to: i64,
) -> Result<Vec<KeptAlarm>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT alarm_id, event_id, fires, event_start, alarm_trigger FROM cera_calendar_alarms \
             WHERE calendar_id = ? AND fires >= ? AND fires <= ? ORDER BY fires, alarm_id",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(from), Box::new(to)]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let alarm = (|| {
                        Some(KeptAlarm {
                            alarm_id: row.get(0).ok()?,
                            event_id: row.get(1).ok()?,
                            fires: row.get(2).ok()?,
                            event_start: row.get(3).ok()?,
                            trigger: row.get(4).ok()?,
                        })
                    })();
                    found.extend(alarm);
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Proton's event kept for `event_id`, if its parts are kept.
pub(crate) async fn kept_event(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<Option<Value>, MailError> {
    tables(tether).await?;
    let raw = tether
        .query_value_opt::<String>(
            "SELECT raw AS value FROM cera_calendar_events WHERE calendar_id = ? AND event_id = ? AND raw IS NOT NULL",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(event_id.to_owned())]),
        )
        .await
        .map_err(sdk)?;
    Ok(raw.and_then(|raw| serde_json::from_str(&raw).ok()))
}

/// The calendar's bootstrap as Proton last gave it (its keys, still locked, its passphrase and its member), kept as
/// the web calendar keeps it until the calendar's keys change.
pub(crate) async fn bootstrap(tether: &mut Tether, calendar_id: &str) -> Result<Option<Value>, MailError> {
    tables(tether).await?;
    let kept = tether
        .query_value_opt::<String>(
            "SELECT bootstrap AS value FROM cera_calendar_bootstraps WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
        )
        .await
        .map_err(sdk)?;
    Ok(kept.and_then(|kept| serde_json::from_str(&kept).ok()))
}

/// The calendars the store holds anything of.
pub(crate) async fn calendars_kept(tether: &mut Tether) -> Result<Vec<String>, MailError> {
    tables(tether).await?;
    tether
        .query_values::<_, String>(
            "SELECT calendar_id AS value FROM cera_calendar_since UNION SELECT calendar_id FROM cera_calendar_ranges              UNION SELECT calendar_id FROM cera_calendar_events",
            vec![],
        )
        .await
        .map_err(sdk)
}

/// The list of calendars as Proton last gave it (`GET calendar/v1`'s answer), for a window opened offline.
pub(crate) async fn list(tether: &mut Tether) -> Result<Option<Value>, MailError> {
    tables(tether).await?;
    let kept = tether.query_value_opt::<String>("SELECT list AS value FROM cera_calendar_list WHERE id = 0", vec![]).await.map_err(sdk)?;
    Ok(kept.and_then(|kept| serde_json::from_str(&kept).ok()))
}

pub(crate) async fn keep_list(tether: &mut Tether, list: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let list = list.to_string();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "INSERT INTO cera_calendar_list (id, list) VALUES (0, ?) ON CONFLICT (id) DO UPDATE SET list = excluded.list",
                params(vec![Box::new(list)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

pub(crate) async fn keep_bootstrap(tether: &mut Tether, calendar_id: &str, bootstrap: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (calendar_id.to_owned(), bootstrap.to_string());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, bootstrap) = row;
            tx.execute(
                "INSERT INTO cera_calendar_bootstraps (calendar_id, bootstrap) VALUES (?, ?) \
                 ON CONFLICT (calendar_id) DO UPDATE SET bootstrap = excluded.bootstrap",
                params(vec![Box::new(calendar), Box::new(bootstrap)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The calendar's own settings as Proton last gave them with its bootstrap or in its change log (its default reminders
/// and length); none where the store has a bootstrap kept without them.
pub(crate) async fn calendar_settings(tether: &mut Tether, calendar_id: &str) -> Result<Option<Value>, MailError> {
    Ok(bootstrap(tether, calendar_id).await?.and_then(|kept| kept.get("CalendarSettings").filter(|settings| settings.is_object()).cloned()))
}

/// Keeps the calendar's own settings with its bootstrap, where one is kept (a calendar never read has none to keep them
/// with, and its bootstrap brings them when it is).
pub(crate) async fn keep_calendar_settings(tether: &mut Tether, calendar_id: &str, settings: &Value) -> Result<(), MailError> {
    let Some(mut kept) = bootstrap(tether, calendar_id).await? else { return Ok(()) };
    kept["CalendarSettings"] = settings.clone();
    keep_bootstrap(tether, calendar_id, &kept).await
}

/// Forgets the calendar's bootstrap, so the next look fetches it again: its keys changed.
pub(crate) async fn forget_bootstrap(tether: &mut Tether, calendar_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("DELETE FROM cera_calendar_bootstraps WHERE calendar_id = ?", params(vec![Box::new(calendar)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Keeps a calendar change made offline, sealed, to send once the connection is back (`edit::ahead`).
pub(crate) async fn queue_change(tether: &mut Tether, calendar_id: &str, items: &Value, ahead: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (calendar_id.to_owned(), items.to_string(), ahead.to_string());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, items, ahead) = row;
            tx.execute(
                "INSERT INTO cera_calendar_outbox (calendar_id, items, ahead) VALUES (?, ?, ?)",
                params(vec![Box::new(calendar), Box::new(items), Box::new(ahead)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The calendar's changes waiting to be sent, oldest first: each one's place in the outbox, its changes and what
/// it put into the store ahead of Proton.
pub(crate) async fn queued_changes(tether: &mut Tether, calendar_id: &str) -> Result<Vec<(i64, Value, Value)>, MailError> {
    tables(tether).await?;
    let rows = tether
        .query_values::<_, String>(
            "SELECT json_array(seq, items, ahead) AS value FROM cera_calendar_outbox WHERE calendar_id = ? ORDER BY seq",
            params(vec![Box::new(calendar_id.to_owned())]),
        )
        .await
        .map_err(sdk)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let row: Value = serde_json::from_str(&row).ok()?;
            let parsed = |at: usize| row[at].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
            Some((row[0].as_i64()?, parsed(1)?, parsed(2)?))
        })
        .collect())
}

pub(crate) async fn replace_queued(tether: &mut Tether, seq: i64, items: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (items.to_string(), seq);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (items, seq) = row;
            tx.execute("UPDATE cera_calendar_outbox SET items = ? WHERE seq = ?", params(vec![Box::new(items), Box::new(seq)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

pub(crate) async fn drop_queued(tether: &mut Tether, seq: i64) -> Result<(), MailError> {
    tables(tether).await?;
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("DELETE FROM cera_calendar_outbox WHERE seq = ?", params(vec![Box::new(seq)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Keeps the ID Cera gave a new event, and Proton's for it once Proton made it.
pub(crate) async fn keep_pending(tether: &mut Tether, calendar_id: &str, pending_id: &str, real_id: Option<&str>) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (pending_id.to_owned(), calendar_id.to_owned(), real_id.map(str::to_owned));
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (pending, calendar, real) = row;
            tx.execute(
                "INSERT INTO cera_calendar_pending (pending_id, calendar_id, real_id) VALUES (?, ?, ?) \
                 ON CONFLICT (pending_id) DO UPDATE SET real_id = excluded.real_id",
                params(vec![Box::new(pending), Box::new(calendar), Box::new(real)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Proton's ID for an event Cera gave an ID of its own, once Proton made it.
pub(crate) async fn pending(tether: &mut Tether, pending_id: &str) -> Result<Option<String>, MailError> {
    tables(tether).await?;
    tether
        .query_value_opt::<String>(
            "SELECT real_id AS value FROM cera_calendar_pending WHERE pending_id = ? AND real_id IS NOT NULL",
            params(vec![Box::new(pending_id.to_owned())]),
        )
        .await
        .map_err(sdk)
}

/// Forgets Cera's own IDs for an event that is gone: Proton deleted it, or refused to make it, or it was made and
/// deleted while it waited.
pub(crate) async fn forget_pending(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let key = (calendar_id.to_owned(), event_id.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id) = key;
            tx.execute(
                "DELETE FROM cera_calendar_pending WHERE calendar_id = ? AND (pending_id = ? OR real_id = ?)",
                params(vec![Box::new(calendar), Box::new(id.clone()), Box::new(id)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Marks `event_ids` of `calendar_id` as having a change on its way to Proton, one more each; marks of an earlier
/// run go.
pub(crate) async fn mark_sending(tether: &mut Tether, calendar_id: &str, event_ids: &[String]) -> Result<(), MailError> {
    if event_ids.is_empty() {
        return Ok(());
    }
    tables(tether).await?;
    let (calendar_id, ids, run) = (calendar_id.to_owned(), event_ids.to_vec(), RUN.clone());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("DELETE FROM cera_calendar_sending WHERE run != ?", params(vec![Box::new(run.clone())])).await?;
            for id in ids {
                tx.execute(
                    "INSERT INTO cera_calendar_sending (calendar_id, event_id, run, count) VALUES (?, ?, ?, 1) \
                     ON CONFLICT (calendar_id, event_id) DO UPDATE SET count = count + 1",
                    params(vec![Box::new(calendar_id.clone()), Box::new(id), Box::new(run.clone())]),
                )
                .await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// One change to each of `event_ids` of `calendar_id` is no longer on its way: Proton answered, or it was taken
/// back, or it waits offline. The mark goes with the last.
pub(crate) async fn unmark_sending(tether: &mut Tether, calendar_id: &str, event_ids: &[String]) -> Result<(), MailError> {
    if event_ids.is_empty() {
        return Ok(());
    }
    tables(tether).await?;
    let (calendar_id, ids) = (calendar_id.to_owned(), event_ids.to_vec());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for id in ids {
                let key = || params(vec![Box::new(calendar_id.clone()), Box::new(id.clone())]);
                tx.execute("UPDATE cera_calendar_sending SET count = count - 1 WHERE calendar_id = ? AND event_id = ?", key()).await?;
                tx.execute("DELETE FROM cera_calendar_sending WHERE calendar_id = ? AND event_id = ? AND count <= 0", key()).await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The events of `calendar_id` with a change of this run on its way to Proton.
pub(crate) async fn sending_marks(tether: &mut Tether, calendar_id: &str) -> Result<std::collections::HashSet<String>, MailError> {
    tables(tether).await?;
    let rows = tether
        .query_values::<_, String>(
            "SELECT event_id AS value FROM cera_calendar_sending WHERE calendar_id = ? AND run = ?",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(RUN.clone())]),
        )
        .await
        .map_err(sdk)?;
    Ok(rows.into_iter().collect())
}

/// Keeps a change made offline that Proton refused, for a window to tell the person.
pub(crate) async fn keep_refusal(tether: &mut Tether, refusal: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let row = refusal.to_string();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("INSERT INTO cera_calendar_refusals (refusal) VALUES (?)", params(vec![Box::new(row)])).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Marks `event_id` of `calendar_id` as having had a change refused, for `why`.
pub(crate) async fn mark_refused(tether: &mut Tether, calendar_id: &str, event_id: &str, why: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let values = params(vec![Box::new(calendar_id.to_owned()), Box::new(event_id.to_owned()), Box::new(why.to_owned())]);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("INSERT OR REPLACE INTO cera_calendar_refused (calendar_id, event_id, why) VALUES (?, ?, ?)", values).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The events of `calendar_id` marked refused, each with why.
pub(crate) async fn refused_marks(tether: &mut Tether, calendar_id: &str) -> Result<std::collections::HashMap<String, String>, MailError> {
    tables(tether).await?;
    let rows = tether
        .query_values::<_, String>(
            "SELECT json_array(event_id, why) AS value FROM cera_calendar_refused WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
        )
        .await
        .map_err(sdk)?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let row: Value = serde_json::from_str(&row).ok()?;
            Some((row[0].as_str()?.to_owned(), row[1].as_str()?.to_owned()))
        })
        .collect())
}

/// Takes the refused mark off `event_ids` of `calendar_id`; whether one had it.
pub(crate) async fn unmark_refused(tether: &mut Tether, calendar_id: &str, event_ids: &[String]) -> Result<bool, MailError> {
    if event_ids.is_empty() {
        return Ok(false);
    }
    tables(tether).await?;
    let marked = refused_marks(tether, calendar_id).await?;
    let gone: Vec<String> = event_ids.iter().filter(|id| marked.contains_key(*id)).cloned().collect();
    if gone.is_empty() {
        return Ok(false);
    }
    let calendar_id = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for id in gone {
                let values = params(vec![Box::new(calendar_id.clone()), Box::new(id)]);
                tx.execute("DELETE FROM cera_calendar_refused WHERE calendar_id = ? AND event_id = ?", values).await?;
            }
            Ok(())
        })
        .await
        .map_err(sdk)?;
    Ok(true)
}

/// The refusals kept, oldest first, forgotten as they are given.
pub(crate) async fn take_refusals(tether: &mut Tether) -> Result<Vec<Value>, MailError> {
    tables(tether).await?;
    let rows = tether
        .query_values::<_, String>("SELECT refusal AS value FROM cera_calendar_refusals ORDER BY seq", vec![])
        .await
        .map_err(sdk)?;
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute("DELETE FROM cera_calendar_refusals", vec![]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)?;
    Ok(rows.into_iter().filter_map(|row| serde_json::from_str(&row).ok()).collect())
}

/// How far the fill of a whole calendar has come (`calendar::whole`): the events Proton listed at its last listing and
/// whether every one is in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WholeState {
    pub total: usize,
    pub whole: bool,
}

/// The state of `calendar_id`'s whole fill; `None` before its events were first listed.
pub(crate) async fn whole_state(tether: &mut Tether, calendar_id: &str) -> Result<Option<WholeState>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT total, whole FROM cera_calendar_whole WHERE calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let row = rows.next().ok().flatten()?;
                let (total, whole) = (row.get::<_, i64>(0).ok()?, row.get::<_, i64>(1).ok()?);
                Some(WholeState { total: usize::try_from(total).unwrap_or_default(), whole: whole != 0 })
            },
        )
        .await
        .map_err(sdk)
}

/// Keeps the state of `calendar_id`'s whole fill.
pub(crate) async fn keep_whole_state(tether: &mut Tether, calendar_id: &str, state: WholeState) -> Result<(), MailError> {
    tables(tether).await?;
    let row = (calendar_id.to_owned(), i64::try_from(state.total).unwrap_or(i64::MAX), i64::from(state.whole));
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, total, whole) = row;
            tx.execute(
                "INSERT INTO cera_calendar_whole (calendar_id, total, whole) VALUES (?, ?, ?) \
                 ON CONFLICT (calendar_id) DO UPDATE SET total = excluded.total, whole = excluded.whole",
                params(vec![Box::new(calendar), Box::new(total), Box::new(whole)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The IDs of every event kept whole for `calendar_id` (one held only by its times, which a change log brought, is not).
pub(crate) async fn event_ids(tether: &mut Tether, calendar_id: &str) -> Result<std::collections::HashSet<String>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT event_id FROM cera_calendar_events WHERE calendar_id = ? AND raw IS NOT NULL",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let mut found = std::collections::HashSet::new();
                while let Ok(Some(row)) = rows.next() {
                    if let Ok(id) = row.get::<_, String>(0) {
                        found.insert(id);
                    }
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// From the first start to the last end among the events kept for `calendar_id` (a series counting by its start),
/// or `None` with no event kept.
pub(crate) async fn events_span(tether: &mut Tether, calendar_id: &str) -> Result<Option<(i64, i64)>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT MIN(start), MAX(CASE WHEN end = ? THEN start ELSE end END) FROM cera_calendar_events WHERE calendar_id = ?",
            params(vec![Box::new(OPEN_END), Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let row = rows.next().ok().flatten()?;
                Some((row.get::<_, i64>(0).ok()?, row.get::<_, i64>(1).ok()?))
            },
        )
        .await
        .map_err(sdk)
}

/// One event as the store keeps it, for the system's calendar (`calendar::mirror`): its span, and Proton's event as
/// the text it was kept as, or `None` while only its times are known.
pub(crate) struct KeptRow {
    pub id: String,
    pub start: i64,
    pub end: i64,
    pub raw: Option<String>,
}

/// One kept event of a calendar with its UID, for the calendars from the system (`calendar::from_system`).
pub(crate) struct UidRow {
    pub id: String,
    pub uid: String,
    pub modified: i64,
    pub raw: Option<String>,
}

/// Every event kept for `calendar_id` whose UID starts with `prefix`: the UID from the index the change log and the
/// fetches keep, else from the event as kept.
pub(crate) async fn uid_rows(tether: &mut Tether, calendar_id: &str, prefix: &str) -> Result<Vec<UidRow>, MailError> {
    tables(tether).await?;
    let rows: Vec<(String, Option<String>, i64, Option<String>)> = tether
        .do_query(
            "SELECT e.event_id, u.uid, e.modified, e.raw FROM cera_calendar_events e LEFT JOIN cera_calendar_uids u \
             ON u.calendar_id = e.calendar_id AND u.event_id = e.event_id WHERE e.calendar_id = ?",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(id), Ok(modified)) = (row.get::<_, String>(0), row.get::<_, i64>(2)) else { continue };
                    found.push((id, row.get::<_, Option<String>>(1).ok().flatten(), modified, row.get::<_, Option<String>>(3).ok().flatten()));
                }
                found
            },
        )
        .await
        .map_err(sdk)?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, uid, modified, raw)| {
            let uid = uid.or_else(|| {
                let raw = raw.as_deref()?;
                // Only an event that could be one of the prefix's is read whole.
                if !raw.contains(prefix) {
                    return None;
                }
                serde_json::from_str::<Value>(raw).ok()?["UID"].as_str().map(str::to_owned)
            })?;
            uid.starts_with(prefix).then_some(UidRow { id, uid, modified, raw })
        })
        .collect())
}

/// The events kept for `calendar_id` whose UID is `uid`, by the index alone: one batch's check in the calendars from
/// the system (`calendar::from_system`), where [`uid_rows`] would read the whole calendar.
pub(crate) async fn uid_rows_of(tether: &mut Tether, calendar_id: &str, uid: &str) -> Result<Vec<UidRow>, MailError> {
    tables(tether).await?;
    let owned = uid.to_owned();
    tether
        .do_query(
            "SELECT e.event_id, e.modified, e.raw FROM cera_calendar_events e JOIN cera_calendar_uids u \
             ON u.calendar_id = e.calendar_id AND u.event_id = e.event_id WHERE e.calendar_id = ? AND u.uid = ?",
            params(vec![Box::new(calendar_id.to_owned()), Box::new(uid.to_owned())]),
            move |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(id), Ok(modified)) = (row.get::<_, String>(0), row.get::<_, i64>(1)) else { continue };
                    found.push(UidRow { id, uid: owned.clone(), modified, raw: row.get::<_, Option<String>>(2).ok().flatten() });
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// Every event kept for `calendar_id`, its text unread, in the order of their IDs.
pub(crate) async fn kept_rows(tether: &mut Tether, calendar_id: &str) -> Result<Vec<KeptRow>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT event_id, start, end, raw FROM cera_calendar_events WHERE calendar_id = ? ORDER BY event_id",
            params(vec![Box::new(calendar_id.to_owned())]),
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(id), Ok(start), Ok(end)) = (row.get::<_, String>(0), row.get::<_, i64>(1), row.get::<_, i64>(2)) else { continue };
                    found.push(KeptRow { id, start, end, raw: row.get::<_, Option<String>>(3).ok().flatten() });
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::gaps;

    #[test]
    fn only_what_is_not_kept_is_asked_for() {
        assert_eq!(gaps(&[], 0, 100), [(0, 100)]);
        assert_eq!(gaps(&[(0, 100)], 10, 90), Vec::<(i64, i64)>::new());
        assert_eq!(gaps(&[(0, 100)], 10, 130), [(100, 130)], "a range a little past the kept one asks for the little");
        assert_eq!(gaps(&[(20, 40), (60, 80)], 0, 100), [(0, 20), (40, 60), (80, 100)]);
        assert_eq!(gaps(&[(20, 40), (60, 80)], 30, 70), [(40, 60)]);
    }
}
