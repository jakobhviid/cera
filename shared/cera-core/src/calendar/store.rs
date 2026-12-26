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

/// Whether the ranges fetched for `calendar_id` hold the whole of `from` to `to` (seconds).
pub(crate) async fn covers(tether: &mut Tether, calendar_id: &str, from: i64, to: i64) -> Result<bool, MailError> {
    tables(tether).await?;
    let ranges = ranges(tether, calendar_id).await?;
    Ok(ranges.iter().any(|(start, end)| *start <= from && to <= *end))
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

/// Keeps Proton's whole event (its parts with it), as a fetch or Proton's answer to a change gives it.
pub(crate) async fn keep_event(tether: &mut Tether, calendar_id: &str, event: &Value) -> Result<(), MailError> {
    tables(tether).await?;
    let (Some((start, end)), Some(id)) = (span(event), event["ID"].as_str()) else { return Ok(()) };
    let row = (calendar_id.to_owned(), id.to_owned(), event["ModifyTime"].as_i64().unwrap_or(0), event.to_string());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id, modified, raw) = row;
            tx.execute(
                "INSERT INTO cera_calendar_events (calendar_id, event_id, start, end, modified, raw) \
                 VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (calendar_id, event_id) DO UPDATE SET \
                 start = excluded.start, end = excluded.end, modified = excluded.modified, raw = excluded.raw",
                params(vec![Box::new(calendar), Box::new(id), Box::new(start), Box::new(end), Box::new(modified), Box::new(raw)]),
            )
            .await?;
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
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id, modified) = row;
            tx.execute(
                "INSERT INTO cera_calendar_events (calendar_id, event_id, start, end, modified, raw) \
                 VALUES (?, ?, ?, ?, ?, NULL) ON CONFLICT (calendar_id, event_id) DO UPDATE SET \
                 start = excluded.start, end = excluded.end, modified = excluded.modified, raw = NULL \
                 WHERE cera_calendar_events.raw IS NULL OR cera_calendar_events.modified < excluded.modified",
                params(vec![Box::new(calendar), Box::new(id), Box::new(start), Box::new(end), Box::new(modified)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Forgets an event Proton deleted.
pub(crate) async fn forget_event(tether: &mut Tether, calendar_id: &str, event_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let key = (calendar_id.to_owned(), event_id.to_owned());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (calendar, id) = key;
            tx.execute(
                "DELETE FROM cera_calendar_events WHERE calendar_id = ? AND event_id = ?",
                params(vec![Box::new(calendar), Box::new(id)]),
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// Forgets what is kept of `calendar_id`, its events, ranges and place in the change log, so its ranges are
/// fetched again: Proton said it cannot tell what changed, or Cera could not keep up.
pub(crate) async fn forget_calendar(tether: &mut Tether, calendar_id: &str) -> Result<(), MailError> {
    tables(tether).await?;
    let calendar = calendar_id.to_owned();
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            for table in ["cera_calendar_events", "cera_calendar_ranges", "cera_calendar_since"] {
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
