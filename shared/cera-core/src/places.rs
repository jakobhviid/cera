//! Where an account's mail is kept, as a sidebar lists it: the system's places (Inbox, Sent, ...), the person's
//! folders as a tree, and their labels, each with its count. Read from the SDK's store, so listing asks Proton
//! nothing; the event loop keeps the counts current.

use mail_common::Sidebar;
use mail_common::datatypes::LabelDescription;
use mail_common::datatypes::labels::custom_folder::CustomFolder;
use mail_core_common::datatypes::SystemLabel;

use crate::core::OpenAccount;
use crate::mail::{MailError, sdk};

/// An account's places, in the order Proton's apps show them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub system: Vec<Place>,
    pub folders: Vec<Place>,
    pub labels: Vec<Place>,
}

/// A place mail is kept: a system folder, one of the person's folders, or a label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The SDK's local ID, for [`OpenAccount::messages`].
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    /// Proton's colour for it, as `#rrggbb`; system places have none.
    pub color: Option<String>,
    /// The number a sidebar shows beside it: its unread messages, or for Scheduled and Snoozed all of them.
    pub count: u64,
    /// The folders inside a folder.
    pub children: Vec<Place>,
}

/// What a place is, for its icon and its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Inbox,
    Drafts,
    Scheduled,
    Outbox,
    Snoozed,
    Sent,
    Starred,
    Spam,
    Archive,
    Trash,
    AllMail,
    /// A system place Cera has no name for yet.
    OtherSystem,
    Folder,
    Label,
}

impl Kind {
    fn of(description: &LabelDescription) -> Self {
        match description {
            LabelDescription::Folder => Self::Folder,
            LabelDescription::Label => Self::Label,
            LabelDescription::System(system) => match system {
                Some(SystemLabel::Inbox) => Self::Inbox,
                Some(SystemLabel::Drafts | SystemLabel::AllDrafts) => Self::Drafts,
                Some(SystemLabel::Scheduled) => Self::Scheduled,
                Some(SystemLabel::Outbox) => Self::Outbox,
                Some(SystemLabel::Snoozed) => Self::Snoozed,
                Some(SystemLabel::Sent | SystemLabel::AllSent) => Self::Sent,
                Some(SystemLabel::Starred) => Self::Starred,
                Some(SystemLabel::Spam) => Self::Spam,
                Some(SystemLabel::Archive) => Self::Archive,
                Some(SystemLabel::Trash) => Self::Trash,
                Some(SystemLabel::AllMail | SystemLabel::AlmostAllMail) => Self::AllMail,
                _ => Self::OtherSystem,
            },
        }
    }
}

fn folder(folder: CustomFolder) -> Place {
    Place {
        id: folder.local_id.as_u64(),
        kind: Kind::of(&folder.description),
        name: folder.name,
        color: folder.color.map(|color| color.to_string()),
        count: folder.unread,
        children: folder.children.into_iter().map(self::folder).collect(),
    }
}

impl OpenAccount {
    /// The account's places, from the SDK's store.
    pub async fn places(&self) -> Result<Places, MailError> {
        let tether = self.context().user_stash().connection();
        let system = Sidebar.system_labels(&tether).await.map_err(sdk)?;
        let folders = Sidebar.custom_folders(&tether).await.map_err(sdk)?;
        let labels = Sidebar.custom_labels(&tether).await.map_err(sdk)?;
        Ok(Places {
            system: system
                .into_iter()
                .map(|label| Place {
                    id: label.local_id.as_u64(),
                    kind: Kind::of(&label.description),
                    name: label.name,
                    color: None,
                    count: label.count,
                    children: Vec::new(),
                })
                .collect(),
            folders: folders.into_iter().map(folder).collect(),
            labels: labels
                .into_iter()
                .map(|label| Place {
                    id: label.local_id.as_u64(),
                    kind: Kind::of(&label.description),
                    name: label.name,
                    color: Some(label.color.to_string()),
                    count: label.unread,
                    children: Vec::new(),
                })
                .collect(),
        })
    }
}
