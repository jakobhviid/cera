//! What the bond keeps in a follower's store (encrypted with its mail, gone with the account): whom it follows and how
//! far it got (`cera_bond`), each copy's link to its original (`cera_bond_links`), and its own contacts from before
//! the bond (`cera_bond_own`). Reading any of it asks Proton nothing.

use std::collections::HashMap;

use mail_stash::params;
use mail_stash::stash::{StashError, Tether};

use super::{OwnContacts, contacts};
use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// How far a follower is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Its own contacts are being brought into the main account.
    Bringing,
    /// The first copy is under way.
    Copying,
    /// The copy is through; its own contacts are deleted next.
    Finishing,
    /// In step: one write per change.
    Following,
}

impl Phase {
    fn key(self) -> &'static str {
        match self {
            Self::Bringing => "bringing",
            Self::Copying => "copying",
            Self::Finishing => "finishing",
            Self::Following => "following",
        }
    }

    fn of_key(key: &str) -> Self {
        match key {
            "bringing" => Self::Bringing,
            "copying" => Self::Copying,
            "finishing" => Self::Finishing,
            _ => Self::Following,
        }
    }
}

/// Whether an account follows, and whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    NotFollowing,
    Follows {
        /// The main account's Proton user ID.
        main: String,
        phase: Phase,
        own: OwnContacts,
    },
}

/// How a follower stands, as the Sync page says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub phase: Option<Phase>,
    /// The main account's contacts with a copy written, and all of them.
    pub copied: usize,
    pub total: usize,
    /// The follower's own contacts brought in (or matched) so far, and all of them to bring.
    pub brought: usize,
    pub to_bring: usize,
    /// The copies changed or deleted in the follower outside Cera, by name: each is replaced by the main account's
    /// version at that person's next change there.
    pub changed_outside: Vec<String>,
    /// What Proton refused, by name, with its words.
    pub refused: Vec<(String, String)>,
}

impl Progress {
    /// The Sync page's line for the follower: "Copied 120 of 400", "Bringing Work's own contacts into Private: 3 of
    /// 12", "In step: 400 contacts".
    pub fn line(&self, main: &str, follower: &str) -> String {
        match self.phase {
            None => format!("{follower} does not follow {main}"),
            Some(Phase::Bringing) => format!("Bringing {follower}'s own contacts into {main}: {} of {}", self.brought, self.to_bring),
            Some(Phase::Copying) => format!("Copied {} of {}", self.copied, self.total),
            Some(Phase::Finishing) => format!("Copied {} of {}. {follower}'s own contacts are deleted next", self.copied, self.total),
            Some(Phase::Following) => format!("In step: {}", contacts(self.copied)),
        }
    }

    /// The line for the copies changed outside Cera, when there are any: "1 copy was changed in Work outside Cera.
    /// Private's version replaces it at its next change".
    pub fn changed_outside_line(&self, main: &str, follower: &str) -> Option<String> {
        match self.changed_outside.len() {
            0 => None,
            1 => Some(format!("1 copy was changed in {follower} outside Cera. {main}'s version replaces it at its next change")),
            n => Some(format!("{n} copies were changed in {follower} outside Cera. {main}'s version replaces each at its next change")),
        }
    }
}

/// The follower's row.
#[derive(Clone, Debug)]
pub(super) struct State {
    pub main: String,
    pub phase: Phase,
    pub own: OwnContacts,
    /// Whether the copies were last written with the keys (Copy Encryption Keys Too).
    pub copy_keys: bool,
    /// The bond joined for `cera-dev`'s live check on the lab accounts: only contacts whose name starts with this are
    /// touched, by every run of it, the app's runner's too ([`super::Options::only`]).
    pub only: Option<String>,
}

/// One copy's link to its original.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    /// The original's Proton ID, in the main account.
    pub original: String,
    pub copy_uid: String,
    pub name: String,
    /// The original's `ModifyTime` when it was last written; -1 to write it again.
    pub main_modified: i64,
    /// The copy's `ModifyTime` as Proton answered the write; -1 to compare its card.
    pub copy_modified: i64,
    /// A key of what was written ([`super::run::key_of`]).
    pub written_key: String,
    /// The copy changed ("changed") or deleted ("deleted") in the follower outside Cera, seen since the last write.
    pub outside: Option<String>,
    /// Why Proton refused the last write, if it did: asked again once the original changes.
    pub refused: Option<String>,
}

/// One of the follower's own contacts from before the bond, and what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Own {
    pub remote_id: String,
    pub name: String,
    /// "waiting", "brought" (made in the main account), "merged" (added to a match there), "matched" (a match there
    /// held all it had), "refused" (kept in the follower, with why), "deleted".
    pub state: String,
    pub why: Option<String>,
}

/// Makes the bond's tables in the account's store, if they are not there yet.
pub(super) async fn tables(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_bond (id INTEGER PRIMARY KEY CHECK (id = 1), main TEXT NOT NULL, phase TEXT NOT NULL, \
                 own TEXT NOT NULL, copy_keys INTEGER NOT NULL, joined_at INTEGER NOT NULL)",
                vec![],
            )
            .await?;
            // A record made before the live check's limit was kept in it gains the column.
            let has_only: i64 = tx.query_value("SELECT COUNT(*) FROM pragma_table_info('cera_bond') WHERE name = 'only_prefix'", vec![]).await?;
            if has_only == 0 {
                tx.execute("ALTER TABLE cera_bond ADD COLUMN only_prefix TEXT", vec![]).await?;
            }
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_bond_links (original TEXT PRIMARY KEY, copy_uid TEXT NOT NULL, name TEXT NOT NULL, \
                 main_modified INTEGER NOT NULL, copy_modified INTEGER NOT NULL, written_key TEXT NOT NULL, outside TEXT, refused TEXT)",
                vec![],
            )
            .await?;
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_bond_own (remote_id TEXT PRIMARY KEY, name TEXT NOT NULL, state TEXT NOT NULL, why TEXT)",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

impl OpenAccount {
    pub(super) async fn bond_state(&self) -> Result<Option<State>, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        tether
            .do_query("SELECT main, phase, own, copy_keys, only_prefix FROM cera_bond WHERE id = 1", vec![], |mut rows| {
                let row = rows.next().ok().flatten()?;
                Some(State {
                    main: row.get(0).ok()?,
                    phase: Phase::of_key(&row.get::<_, String>(1).ok()?),
                    own: OwnContacts::of_key(&row.get::<_, String>(2).ok()?),
                    copy_keys: row.get::<_, i64>(3).ok()? != 0,
                    only: row.get::<_, Option<String>>(4).ok().flatten(),
                })
            })
            .await
            .map_err(sdk)
    }

    pub(super) async fn set_bond_state(&self, state: Option<&State>) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        let state = state.cloned();
        let now = jiff::Timestamp::now().as_second();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                match state {
                    Some(state) => {
                        tx.execute(
                            "INSERT INTO cera_bond (id, main, phase, own, copy_keys, joined_at, only_prefix) VALUES (1, ?, ?, ?, ?, ?, ?) \
                             ON CONFLICT (id) DO UPDATE SET main = excluded.main, phase = excluded.phase, own = excluded.own, \
                             copy_keys = excluded.copy_keys, only_prefix = excluded.only_prefix",
                            params![state.main, state.phase.key().to_owned(), state.own.key().to_owned(), i64::from(state.copy_keys), now, state.only],
                        )
                        .await?;
                    }
                    None => {
                        tx.execute("DELETE FROM cera_bond", vec![]).await?;
                        tx.execute("DELETE FROM cera_bond_links", vec![]).await?;
                        tx.execute("DELETE FROM cera_bond_own", vec![]).await?;
                    }
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// The follower's links, by original.
    pub(super) async fn bond_links(&self) -> Result<HashMap<String, Link>, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        tether
            .do_query(
                "SELECT original, copy_uid, name, main_modified, copy_modified, written_key, outside, refused FROM cera_bond_links",
                vec![],
                |mut rows| {
                    let mut found = HashMap::new();
                    while let Ok(Some(row)) = rows.next() {
                        let read = || -> Result<Link, mail_stash::rusqlite::Error> {
                            Ok(Link {
                                original: row.get(0)?,
                                copy_uid: row.get(1)?,
                                name: row.get(2)?,
                                main_modified: row.get(3)?,
                                copy_modified: row.get(4)?,
                                written_key: row.get(5)?,
                                outside: row.get(6)?,
                                refused: row.get(7)?,
                            })
                        };
                        if let Ok(link) = read() {
                            found.insert(link.original.clone(), link);
                        }
                    }
                    found
                },
            )
            .await
            .map_err(sdk)
    }

    /// Notes `kept` and forgets the links of `forgotten` (originals), in one write.
    pub(super) async fn note_links(&self, kept: &[Link], forgotten: &[String]) -> Result<(), MailError> {
        if kept.is_empty() && forgotten.is_empty() {
            return Ok(());
        }
        let mut tether = self.context().user_stash().connection();
        let (kept, forgotten) = (kept.to_vec(), forgotten.to_vec());
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for link in kept {
                    tx.execute(
                        "INSERT OR REPLACE INTO cera_bond_links (original, copy_uid, name, main_modified, copy_modified, written_key, outside, refused) \
                         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
                        params![link.original, link.copy_uid, link.name, link.main_modified, link.copy_modified, link.written_key, link.outside, link.refused],
                    )
                    .await?;
                }
                for original in forgotten {
                    tx.execute("DELETE FROM cera_bond_links WHERE original = ?", params![original]).await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }

    /// The follower's own contacts from before the bond.
    pub(super) async fn bond_own(&self) -> Result<Vec<Own>, MailError> {
        let mut tether = self.context().user_stash().connection();
        tables(&mut tether).await?;
        tether
            .do_query("SELECT remote_id, name, state, why FROM cera_bond_own ORDER BY name, remote_id", vec![], |mut rows| {
                let mut found = Vec::new();
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(remote_id), Ok(name), Ok(state), Ok(why)) = (row.get(0), row.get(1), row.get(2), row.get(3)) {
                        found.push(Own { remote_id, name, state, why });
                    }
                }
                found
            })
            .await
            .map_err(sdk)
    }

    pub(super) async fn note_own(&self, own: &[Own]) -> Result<(), MailError> {
        if own.is_empty() {
            return Ok(());
        }
        let mut tether = self.context().user_stash().connection();
        let own = own.to_vec();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                for row in own {
                    tx.execute(
                        "INSERT OR REPLACE INTO cera_bond_own (remote_id, name, state, why) VALUES (?, ?, ?, ?)",
                        params![row.remote_id, row.name, row.state, row.why],
                    )
                    .await?;
                }
                Ok(())
            })
            .await
            .map_err(sdk)
    }
}

/// Whether `follower` follows, and whom: its store only.
pub async fn standing(follower: &OpenAccount) -> Result<Standing, MailError> {
    Ok(match follower.bond_state().await? {
        None => Standing::NotFollowing,
        Some(state) => Standing::Follows { main: state.main, phase: state.phase, own: state.own },
    })
}

/// How far `follower` is in following `main`, from both stores: no request.
pub async fn progress(main: &OpenAccount, follower: &OpenAccount, options: &super::Options) -> Result<Progress, MailError> {
    let Some(state) = follower.bond_state().await? else { return Ok(Progress::default()) };
    let options = &options.limited_by(state.only.as_deref());
    let originals = super::run::originals(main, options).await?;
    let links = follower.bond_links().await?;
    let own = follower.bond_own().await?;
    let copied = originals.iter().filter(|original| links.get(&original.remote_id).is_some_and(|link| link.refused.is_none())).count();
    let mut changed_outside: Vec<String> = links.values().filter(|link| link.outside.is_some()).map(|link| link.name.clone()).collect();
    changed_outside.sort();
    let mut refused: Vec<(String, String)> =
        links.values().filter_map(|link| link.refused.clone().map(|why| (link.name.clone(), why))).collect();
    refused.extend(own.iter().filter(|own| own.state == "refused").map(|own| (own.name.clone(), own.why.clone().unwrap_or_default())));
    refused.sort();
    let bringing = state.own == OwnContacts::BringIntoMain;
    Ok(Progress {
        phase: Some(state.phase),
        copied,
        total: originals.len(),
        brought: if bringing { own.iter().filter(|own| own.state != "waiting").count() } else { 0 },
        to_bring: if bringing { own.len() } else { 0 },
        changed_outside,
        refused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sync_pages_lines_say_how_far_it_is() {
        let progress = |phase, copied, total| Progress { phase: Some(phase), copied, total, brought: 3, to_bring: 12, ..Progress::default() };
        assert_eq!(progress(Phase::Copying, 120, 400).line("Private", "Work"), "Copied 120 of 400");
        assert_eq!(progress(Phase::Bringing, 0, 400).line("Private", "Work"), "Bringing Work's own contacts into Private: 3 of 12");
        assert_eq!(progress(Phase::Following, 400, 400).line("Private", "Work"), "In step: 400 contacts");
        assert_eq!(
            progress(Phase::Finishing, 400, 400).line("Private", "Work"),
            "Copied 400 of 400. Work's own contacts are deleted next"
        );
        assert_eq!(Progress::default().line("Private", "Work"), "Work does not follow Private");
        let mut changed = progress(Phase::Following, 2, 2);
        assert_eq!(changed.changed_outside_line("Private", "Work"), None);
        changed.changed_outside = vec!["Anna".to_owned()];
        assert_eq!(
            changed.changed_outside_line("Private", "Work").as_deref(),
            Some("1 copy was changed in Work outside Cera. Private's version replaces it at its next change")
        );
        for phase in [Phase::Bringing, Phase::Copying, Phase::Finishing, Phase::Following] {
            assert_eq!(Phase::of_key(phase.key()), phase);
        }
    }
}
