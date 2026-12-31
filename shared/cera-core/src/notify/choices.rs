//! Which new mail each account notifies of (DESIGN.md, "Settings and Preferences", Notifications: "New mail per
//! account"): the Inbox only, the Inbox and chosen folders, or none. Reminders and invitations are one setting for
//! every account, Cera's own (`cera_core::preferences`). Every account is a key (AGENTS.md), so each keeps its own, in a table of Cera's in the account's own store: encrypted with its mail, gone with the account, and gone
//! with the local IDs of the chosen folders it names when the SDK starts the store over. Cera's own, never Proton's.

use std::collections::BTreeSet;

use mail_stash::stash::{StashError, Tether};

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// Which new mail notifies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewMail {
    /// The Inbox only (DESIGN.md's default).
    #[default]
    InboxOnly,
    /// The Inbox and the folders and labels chosen.
    InboxAndChosen,
    None,
}

impl NewMail {
    pub const ALL: [NewMail; 3] = [NewMail::InboxOnly, NewMail::InboxAndChosen, NewMail::None];

    /// Its words in Preferences.
    pub fn title(self) -> &'static str {
        match self {
            NewMail::InboxOnly => "Inbox Only",
            NewMail::InboxAndChosen => "Inbox and Chosen Folders",
            NewMail::None => "None",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            NewMail::InboxOnly => "inbox",
            NewMail::InboxAndChosen => "chosen",
            NewMail::None => "none",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "chosen" => NewMail::InboxAndChosen,
            "none" => NewMail::None,
            _ => NewMail::InboxOnly,
        }
    }
}

/// One account's new-mail notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    pub new_mail: NewMail,
    /// The places (the SDK's local IDs) that notify beside the Inbox with [`NewMail::InboxAndChosen`].
    pub chosen: BTreeSet<u64>,
}

impl Choices {
    /// The places whose new mail notifies, `inbox` the account's Inbox: none for [`NewMail::None`].
    pub fn places(&self, inbox: u64) -> BTreeSet<u64> {
        match self.new_mail {
            NewMail::InboxOnly => BTreeSet::from([inbox]),
            NewMail::InboxAndChosen => self.chosen.iter().copied().chain([inbox]).collect(),
            NewMail::None => BTreeSet::new(),
        }
    }
}

/// The folders (with those inside them, by their path) and labels new mail may notify from beside the Inbox, each with
/// its local ID and the name Settings shows for it.
pub fn choosable(places: &crate::places::Places) -> Vec<(u64, String)> {
    fn folders(into: &mut Vec<(u64, String)>, places: &[crate::places::Place], path: &str) {
        for place in places {
            let name = if path.is_empty() { place.name.clone() } else { format!("{path} / {}", place.name) };
            into.push((place.id, name.clone()));
            folders(into, &place.children, &name);
        }
    }
    let mut found = Vec::new();
    folders(&mut found, &places.folders, "");
    found.extend(places.labels.iter().map(|label| (label.id, label.name.clone())));
    found
}

impl OpenAccount {
    /// The account's notification settings, as kept on this computer; the defaults until changed. Reads the store.
    pub async fn notification_choices(&self) -> Result<Choices, MailError> {
        let mut tether = self.context().user_stash().connection();
        table(&mut tether).await?;
        let kept = tether
            .do_query("SELECT new_mail, chosen FROM cera_notify_choices WHERE id = 0", vec![], |mut rows| match rows.next() {
                Ok(Some(row)) => Some((row.get::<_, String>(0).unwrap_or_default(), row.get::<_, String>(1).unwrap_or_default())),
                _ => None,
            })
            .await
            .map_err(sdk)?;
        Ok(match kept {
            Some((new_mail, chosen)) => Choices {
                new_mail: NewMail::from_key(&new_mail),
                chosen: chosen.split(',').filter_map(|id| id.trim().parse().ok()).collect(),
            },
            None => Choices::default(),
        })
    }

    /// Keeps the account's notification settings.
    pub async fn set_notification_choices(&self, choices: &Choices) -> Result<(), MailError> {
        let mut tether = self.context().user_stash().connection();
        table(&mut tether).await?;
        let chosen = choices.chosen.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let new_mail = choices.new_mail.key().to_owned();
        tether
            .write_tx(async |tx| -> Result<(), StashError> {
                tx.execute(
                    "INSERT INTO cera_notify_choices (id, new_mail, chosen) VALUES (0, ?, ?) \
                     ON CONFLICT (id) DO UPDATE SET new_mail = excluded.new_mail, chosen = excluded.chosen",
                    vec![Box::new(new_mail), Box::new(chosen)],
                )
                .await?;
                Ok(())
            })
            .await
            .map_err(sdk)
    }
}

async fn table(tether: &mut Tether) -> Result<(), MailError> {
    tether
        .write_tx(async |tx| -> Result<(), StashError> {
            tx.execute(
                "CREATE TABLE IF NOT EXISTS cera_notify_choices (id INTEGER PRIMARY KEY CHECK (id = 0), new_mail TEXT NOT NULL, \
                 chosen TEXT NOT NULL)",
                vec![],
            )
            .await?;
            Ok(())
        })
        .await
        .map_err(sdk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inbox_by_default_and_chosen_places_only_when_asked() {
        let mut choices = Choices { chosen: BTreeSet::from([42]), ..Choices::default() };
        assert_eq!(choices.places(1), BTreeSet::from([1]), "the chosen wait for Inbox and Chosen Folders");
        choices.new_mail = NewMail::InboxAndChosen;
        assert_eq!(choices.places(1), BTreeSet::from([1, 42]));
        choices.new_mail = NewMail::None;
        assert!(choices.places(1).is_empty());
    }

    #[test]
    fn each_choice_reads_back_from_its_key() {
        for choice in NewMail::ALL {
            assert_eq!(NewMail::from_key(choice.key()), choice);
        }
        assert_eq!(NewMail::from_key("something new"), NewMail::InboxOnly, "an unknown key is the default");
    }
}
