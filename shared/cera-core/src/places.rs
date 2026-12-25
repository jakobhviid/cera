//! Where an account's mail is kept, as a sidebar lists it: the system's places (Inbox, Sent, ...), the person's
//! folders as a tree, and their labels, each with its count. Read from the SDK's store, so listing asks Proton
//! nothing; the event loop keeps the counts current.

use mail_action_queue::observers::ActionAwaiter;
use mail_common::Sidebar;
use mail_common::actions::labels::{Create, Delete, Update};
use mail_core_common::datatypes::{LabelType, LocalLabelId, WellKnownLabelColor};
use mail_core_common::models::Label;
use mail_stash::orm::Model as _;
use mail_common::datatypes::LabelDescription;
use mail_common::datatypes::labels::custom_folder::CustomFolder;
use mail_core_common::datatypes::SystemLabel;

use crate::core::OpenAccount;
use crate::actions::{Pending, failed};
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

/// The colours Proton lets folders and labels have, as (name, `#rrggbb`), in Proton's order.
pub fn palette() -> Vec<(&'static str, &'static str)> {
    use WellKnownLabelColor::*;
    [
        Purple, Pink, Strawberry, Carrot, Sahara, Enzian, Plum, Cerise, Copper, Soil, Slateblue, Pacific, Reef, Fern,
        Olive, Cobalt, Ocean, Pine, Forest, Pickle,
    ]
    .into_iter()
    .map(|colour| (colour.name(), colour.hex_code()))
    .collect()
}

fn colour(hex: &str) -> Result<WellKnownLabelColor, MailError> {
    WellKnownLabelColor::from_hex_code(&hex.to_uppercase())
        .ok_or_else(|| MailError::Sdk(format!("{hex} is not one of Proton's colours (places::palette)")))
}

/// A place made in the store and on its way to Proton.
pub struct Created {
    /// Its local ID, which stays when Proton has it.
    pub id: u64,
    pub pending: Pending,
}

impl OpenAccount {
    /// Makes a folder, inside `parent` when given, in one of Proton's colours ([`palette`]).
    pub async fn create_folder(
        &self,
        name: &str,
        colour_hex: &str,
        parent: Option<u64>,
        notify: bool,
    ) -> Result<Created, MailError> {
        let create = Create::new_custom_folder(parent.map(LocalLabelId::from), name.to_owned(), colour(colour_hex)?, notify);
        self.create(create, name, LabelType::Folder).await
    }

    /// Makes a label in one of Proton's colours ([`palette`]).
    pub async fn create_label(&self, name: &str, colour_hex: &str) -> Result<Created, MailError> {
        let create = Create::new_custom_label(name.to_owned(), colour(colour_hex)?);
        self.create(create, name, LabelType::Label).await
    }

    async fn create(&self, create: Create, name: &str, kind: LabelType) -> Result<Created, MailError> {
        let queue = self.context().action_queue();
        let finished = ActionAwaiter::new(queue);
        let queued = queue.queue_action(create).await.map_err(|error| failed::<Create>(&error))?;
        // The SDK keeps the new place's ID to itself; Proton's names are unique within a kind.
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_name_kind(name.to_owned(), kind, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("the new {name} is not in the store")))?;
        Ok(Created { id: label.id().as_u64(), pending: Pending::new(finished, queued.id, failed::<Create>) })
    }

    /// Renames, recolours or moves a folder (to the top when `parent` is `None`).
    pub async fn edit_folder(
        &self,
        id: u64,
        name: &str,
        colour_hex: &str,
        parent: Option<u64>,
        notify: bool,
    ) -> Result<Pending, MailError> {
        let update = Update::new_custom_folder(
            id.into(),
            parent.map(LocalLabelId::from),
            name.to_owned(),
            colour(colour_hex)?,
            notify,
        );
        self.queue_place(update).await
    }

    /// Renames or recolours a label.
    pub async fn edit_label(&self, id: u64, name: &str, colour_hex: &str) -> Result<Pending, MailError> {
        self.queue_place(Update::new_custom_label(id.into(), name.to_owned(), colour(colour_hex)?)).await
    }

    /// Deletes a folder (and the folders inside it) or a label; the messages in it stay, in their other places.
    pub async fn delete_place(&self, id: u64) -> Result<Pending, MailError> {
        self.queue_place(Delete::new(id.into())).await
    }

    async fn queue_place<T>(&self, action: T) -> Result<Pending, MailError>
    where
        T: mail_action_queue::action::Action<mail_stash::UserDb>,
        T::Error: std::error::Error + 'static,
    {
        let queue = self.context().action_queue();
        let finished = ActionAwaiter::new(queue);
        let queued = queue.queue_action(action).await.map_err(|error| failed::<T>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<T>))
    }
}
