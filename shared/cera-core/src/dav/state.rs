//! What the DAV server keeps of each collection, in the account's own store (encrypted with its mail, gone with the
//! account): each item's name in the collection, its UID and the ETag last listed, and a count that rises with every
//! change, from which sync tokens are made (RFC 6578). A listing compares the store with it and writes only what
//! changed, so clients that poll make no write either while nothing changes.
//!
//! What it keeps can all be made again: lost, a client's next sync lists the collection afresh (its token no longer
//! answers, `valid-sync-token`), and an item a client named keeps a name Cera gives it.

use std::collections::{BTreeMap, HashMap};

use mail_stash::params;
use mail_stash::stash::{StashError, Tether};

use super::{Changes, DavError, Entry, Listing};
use crate::mail::{MailError, sdk};

/// The most items gone that are remembered per collection; a token older than the oldest of them lists afresh.
const GONE_KEPT: usize = 1000;

/// One item as the store has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Current {
    /// Its ETag, or `None` while the store holds it only in part (an event known by its times alone, a contact
    /// whose card has not come yet): it stays as last listed until it is whole again.
    pub etag: Option<String>,
    pub span: Option<(i64, i64)>,
    /// Whether a client may only read it: an event with guests or an invitation, which Cera's own windows change.
    pub read_only: bool,
}

#[derive(Clone, Debug)]
struct Row {
    name: String,
    key: String,
    etag: String,
    seq: i64,
    gone: bool,
}

async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_dav_collections (collection TEXT PRIMARY KEY, generation TEXT NOT NULL, \
                 seq INTEGER NOT NULL, floor INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_dav_items (collection TEXT NOT NULL, name TEXT NOT NULL, key TEXT NOT NULL, \
                 etag TEXT NOT NULL, seq INTEGER NOT NULL, gone INTEGER NOT NULL, PRIMARY KEY (collection, name))",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

/// The collection's generation, count and the oldest count a token may name, made at once if new.
async fn collection(tether: &mut Tether, collection: &str) -> Result<(String, i64, i64), MailError> {
    tables(tether).await?;
    let found = tether
        .do_query(
            "SELECT generation, seq, floor FROM cera_dav_collections WHERE collection = ?",
            params![collection.to_owned()],
            |mut rows| {
                let row = rows.next().ok().flatten()?;
                Some((row.get::<_, String>(0).ok()?, row.get::<_, i64>(1).ok()?, row.get::<_, i64>(2).ok()?))
            },
        )
        .await
        .map_err(sdk)?;
    if let Some(found) = found {
        return Ok(found);
    }
    let generation = hex::encode(mail_crypto_inbox::proton_crypto::generate_secure_random_bytes::<6>());
    let made = (collection.to_owned(), generation.clone());
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (collection, generation) = made;
            tx.execute(
                "INSERT OR IGNORE INTO cera_dav_collections (collection, generation, seq, floor) VALUES (?, ?, 0, 0)",
                params![collection, generation],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)?;
    Ok((generation, 0, 0))
}

async fn rows(tether: &mut Tether, collection: &str) -> Result<Vec<Row>, MailError> {
    tether
        .do_query(
            "SELECT name, key, etag, seq, gone FROM cera_dav_items WHERE collection = ?",
            params![collection.to_owned()],
            |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    let (Ok(name), Ok(key), Ok(etag), Ok(seq), Ok(gone)) =
                        (row.get::<_, String>(0), row.get::<_, String>(1), row.get::<_, String>(2), row.get::<_, i64>(3), row.get::<_, i64>(4))
                    else {
                        continue;
                    };
                    found.push(Row { name, key, etag, seq, gone: gone != 0 });
                }
                found
            },
        )
        .await
        .map_err(sdk)
}

/// The token of a collection's state.
fn token(generation: &str, seq: i64) -> String {
    format!("urn:cera:sync:{generation}:{seq}")
}

/// The name an item is given when no client named it: its UID where that is a plain name, else a tag of it.
pub(crate) fn default_name(key: &str, suffix: &str) -> String {
    let plain = !key.is_empty() && key.len() <= 120 && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@'));
    let stem = if plain { key.to_owned() } else { super::tag("item", key) };
    format!("{stem}{suffix}")
}

/// One write to the record: rows set (inserted or replaced by name) and the collection's new count.
struct Plan {
    set: Vec<Row>,
    seq: i64,
}

/// What a listing changes in the record, from `current` (by UID) and the rows kept: new items named, changed ones
/// given their ETag, those gone marked; each at the collection's next count. `named` are names clients gave (by UID).
fn plan(current: &BTreeMap<String, Current>, rows: &[Row], seq: i64, suffix: &str) -> Plan {
    let next = seq + 1;
    let mut set = Vec::new();
    let active: HashMap<&str, &Row> = rows.iter().filter(|row| !row.gone).map(|row| (row.key.as_str(), row)).collect();
    let mut taken: std::collections::HashSet<String> = rows.iter().filter(|row| !row.gone).map(|row| row.name.clone()).collect();
    for (key, now) in current {
        match (active.get(key.as_str()), &now.etag) {
            (Some(row), Some(etag)) if row.etag != *etag => set.push(Row { etag: etag.clone(), seq: next, ..(*row).clone() }),
            (Some(_), _) | (None, None) => {}
            (None, Some(etag)) => {
                let wanted = default_name(key, suffix);
                let name = if taken.contains(&wanted) {
                    let stem = wanted.strip_suffix(suffix).unwrap_or(&wanted).to_owned();
                    (2..).map(|n| format!("{stem}-{n}{suffix}")).find(|name| !taken.contains(name)).unwrap_or(wanted)
                } else {
                    wanted
                };
                taken.insert(name.clone());
                set.push(Row { name, key: key.clone(), etag: etag.clone(), seq: next, gone: false });
            }
        }
    }
    for row in rows.iter().filter(|row| !row.gone && !current.contains_key(&row.key)) {
        set.push(Row { seq: next, gone: true, ..row.clone() });
    }
    Plan { seq: if set.is_empty() { seq } else { next }, set }
}

async fn write(tether: &mut Tether, collection: &str, plan: Plan, rows: &[Row], floor: i64) -> Result<i64, MailError> {
    if plan.set.is_empty() {
        return Ok(floor);
    }
    // The oldest items gone are forgotten past [`GONE_KEPT`]; a token from before them lists afresh.
    let mut gone: Vec<(i64, String)> = rows.iter().filter(|row| row.gone).map(|row| (row.seq, row.name.clone())).collect();
    gone.extend(plan.set.iter().filter(|row| row.gone).map(|row| (row.seq, row.name.clone())));
    let set_names: std::collections::HashSet<&str> = plan.set.iter().filter(|row| !row.gone).map(|row| row.name.as_str()).collect();
    gone.retain(|(_, name)| !set_names.contains(name.as_str()));
    gone.sort();
    let forget: Vec<(i64, String)> = if gone.len() > GONE_KEPT { gone[..gone.len() - GONE_KEPT].to_vec() } else { Vec::new() };
    let floor = forget.iter().map(|(seq, _)| *seq).max().map_or(floor, |seq| seq.max(floor));
    let owned = (collection.to_owned(), plan, forget, floor);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (collection, plan, forget, floor) = owned;
            for row in plan.set {
                tx.execute(
                    "INSERT INTO cera_dav_items (collection, name, key, etag, seq, gone) VALUES (?, ?, ?, ?, ?, ?) \
                     ON CONFLICT (collection, name) DO UPDATE SET key = excluded.key, etag = excluded.etag, seq = excluded.seq, gone = excluded.gone",
                    params![collection.clone(), row.name, row.key, row.etag, row.seq, i64::from(row.gone)],
                )
                .await?;
            }
            for (_, name) in forget {
                tx.execute("DELETE FROM cera_dav_items WHERE collection = ? AND name = ? AND gone = 1", params![collection.clone(), name]).await?;
            }
            tx.execute("UPDATE cera_dav_collections SET seq = ?, floor = ? WHERE collection = ?", params![plan.seq, floor, collection]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)?;
    Ok(floor)
}

/// The collection's items now: the record brought in step with `current` (by UID), and the token of it.
pub(crate) async fn listing(tether: &mut Tether, collection: &str, current: &BTreeMap<String, Current>, suffix: &str) -> Result<Listing, MailError> {
    let (generation, seq, floor) = self::collection(tether, collection).await?;
    let rows = rows(tether, collection).await?;
    let plan = plan(current, &rows, seq, suffix);
    let seq_now = plan.seq;
    let set = plan.set.clone();
    write(tether, collection, plan, &rows, floor).await?;
    let mut by_name: BTreeMap<String, Row> = rows.into_iter().map(|row| (row.name.clone(), row)).collect();
    for row in set {
        by_name.insert(row.name.clone(), row);
    }
    let entries = by_name
        .into_values()
        .filter(|row| !row.gone)
        .map(|row| {
            let now = current.get(&row.key);
            Entry { span: now.and_then(|now| now.span), read_only: now.is_some_and(|now| now.read_only), name: row.name, etag: row.etag, key: row.key }
        })
        .collect();
    Ok(Listing { token: token(&generation, seq_now), entries })
}

/// What changed since `since` (empty: everything), after bringing the record in step as [`listing`] does.
pub(crate) async fn changes(
    tether: &mut Tether,
    collection: &str,
    current: &BTreeMap<String, Current>,
    suffix: &str,
    since: &str,
) -> Result<Result<Changes, DavError>, MailError> {
    let listing = listing(tether, collection, current, suffix).await?;
    if since.is_empty() {
        return Ok(Ok(Changes { token: listing.token, changed: listing.entries, gone: Vec::new() }));
    }
    let (generation, seq, floor) = self::collection(tether, collection).await?;
    let asked = since.strip_prefix("urn:cera:sync:").and_then(|rest| rest.rsplit_once(':'));
    let Some((asked_generation, asked_seq)) = asked else { return Ok(Err(DavError::InvalidSyncToken)) };
    let Ok(asked_seq) = asked_seq.parse::<i64>() else { return Ok(Err(DavError::InvalidSyncToken)) };
    if asked_generation != generation || asked_seq < floor || asked_seq > seq {
        return Ok(Err(DavError::InvalidSyncToken));
    }
    let rows = rows(tether, collection).await?;
    let changed_names: std::collections::HashSet<String> = rows.iter().filter(|row| !row.gone && row.seq > asked_seq).map(|row| row.name.clone()).collect();
    let changed = listing.entries.into_iter().filter(|entry| changed_names.contains(&entry.name)).collect();
    let mut gone: Vec<String> = rows.into_iter().filter(|row| row.gone && row.seq > asked_seq).map(|row| row.name).collect();
    gone.sort();
    Ok(Ok(Changes { token: listing.token, changed, gone }))
}

/// The UID of the item named `name`, if it is there.
pub(crate) async fn key_of(tether: &mut Tether, collection: &str, name: &str) -> Result<Option<String>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT key FROM cera_dav_items WHERE collection = ? AND name = ? AND gone = 0",
            params![collection.to_owned(), name.to_owned()],
            |mut rows| rows.next().ok().flatten().and_then(|row| row.get::<_, String>(0).ok()),
        )
        .await
        .map_err(sdk)
}

/// The name of the item with the UID `key`, if it is there.
pub(crate) async fn name_of(tether: &mut Tether, collection: &str, key: &str) -> Result<Option<String>, MailError> {
    tables(tether).await?;
    tether
        .do_query(
            "SELECT name FROM cera_dav_items WHERE collection = ? AND key = ? AND gone = 0",
            params![collection.to_owned(), key.to_owned()],
            |mut rows| rows.next().ok().flatten().and_then(|row| row.get::<_, String>(0).ok()),
        )
        .await
        .map_err(sdk)
}

/// Names the item with the UID `key` as a client named it, `name`, once it made it: the next listing gives it that
/// name, and the ETag Cera keeps for it.
pub(crate) async fn name_item(tether: &mut Tether, collection: &str, name: &str, key: &str) -> Result<(), MailError> {
    let (_, seq, _) = self::collection(tether, collection).await?;
    let owned = (collection.to_owned(), name.to_owned(), key.to_owned(), seq + 1);
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            let (collection, name, key, seq) = owned;
            // Under another name already (listed before the client's write was answered): the client's name wins.
            tx.execute("DELETE FROM cera_dav_items WHERE collection = ? AND key = ? AND gone = 0", params![collection.clone(), key.clone()]).await?;
            tx.execute(
                "INSERT INTO cera_dav_items (collection, name, key, etag, seq, gone) VALUES (?, ?, ?, '', ?, 0) \
                 ON CONFLICT (collection, name) DO UPDATE SET key = excluded.key, etag = '', seq = excluded.seq, gone = 0",
                params![collection.clone(), name, key, seq],
            )
            .await?;
            tx.execute("UPDATE cera_dav_collections SET seq = ? WHERE collection = ?", params![seq, collection]).await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now(entries: &[(&str, Option<&str>)]) -> BTreeMap<String, Current> {
        entries.iter().map(|(key, etag)| ((*key).to_owned(), Current { etag: etag.map(str::to_owned), span: None, read_only: false })).collect()
    }

    #[test]
    fn a_plan_names_new_items_and_marks_changed_and_gone_ones() {
        let rows = vec![
            Row { name: "a.ics".into(), key: "a".into(), etag: "1".into(), seq: 1, gone: false },
            Row { name: "b.ics".into(), key: "b".into(), etag: "1".into(), seq: 1, gone: false },
            Row { name: "c.ics".into(), key: "c".into(), etag: "1".into(), seq: 1, gone: false },
        ];
        let current = now(&[("a", Some("1")), ("b", Some("2")), ("d", Some("1")), ("c", None)]);
        let planned = plan(&current, &rows, 1, ".ics");
        assert_eq!(planned.seq, 2);
        let names: Vec<(&str, &str, bool)> = planned.set.iter().map(|row| (row.name.as_str(), row.etag.as_str(), row.gone)).collect();
        assert_eq!(names, [("b.ics", "2", false), ("d.ics", "1", false)], "c held as it was while the store has it in part");
        let gone = plan(&now(&[("a", Some("1"))]), &rows, 1, ".ics");
        let gone: Vec<&str> = gone.set.iter().filter(|row| row.gone).map(|row| row.name.as_str()).collect();
        assert_eq!(gone, ["b.ics", "c.ics"]);
        let same = plan(&now(&[("a", Some("1")), ("b", Some("1")), ("c", Some("1"))]), &rows, 1, ".ics");
        assert!(same.set.is_empty() && same.seq == 1, "nothing changed, nothing written");
    }

    #[test]
    fn a_name_is_the_uid_where_it_is_plain_and_never_taken_twice() {
        assert_eq!(default_name("abc-123@proton.me", ".ics"), "abc-123@proton.me.ics");
        let odd = default_name("a/b c", ".ics");
        assert!(odd.ends_with(".ics") && odd.len() == 20 && !odd.contains('/'), "{odd}");
        let rows = vec![Row { name: "x.vcf".into(), key: "other".into(), etag: "1".into(), seq: 1, gone: false }];
        let planned = plan(&now(&[("other", Some("1")), ("x", Some("1"))]), &rows, 1, ".vcf");
        assert_eq!(planned.set[0].name, "x-2.vcf");
    }
}
