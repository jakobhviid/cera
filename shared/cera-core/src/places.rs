//! Where an account's mail is kept, as a sidebar lists it: the system's places (Inbox, Sent, ...), the person's
//! folders as a tree, and their labels, each with its count. Read from the SDK's store, so listing asks Proton
//! nothing; the event loop keeps the counts current.

use std::time::Duration;

use mail_common::Sidebar;
use mail_common::models::ConversationCounter;
use mail_common::actions::labels::{Create, Delete, Update};
use mail_core_common::datatypes::{LabelType, LocalLabelId, WellKnownLabelColor};
use mail_core_common::models::{Label, ModelExtension as _};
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
    /// How the account's folders are coloured (Proton's mail settings).
    pub folder_colours: FolderColours,
}

/// Proton's "Use folder colors" and "Inherit color from parent folder" (`EnableFolderColor`,
/// `InheritParentFolderColor`), as the account's store has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderColours {
    pub shown: bool,
    pub inherited: bool,
}

impl Places {
    /// The colour a folder is shown in, as the web app's `useFolderColor` gives it: none unless folder colours are
    /// on; with Inherit, the colour of the folder at the top it is in (`root`, the folder itself at the top), else its
    /// own.
    pub fn folder_colour<'a>(&self, folder: &'a Place, root: &'a Place) -> Option<&'a str> {
        let colours = self.folder_colours;
        if !colours.shown {
            return None;
        }
        if colours.inherited { root.color.as_deref() } else { folder.color.as_deref() }
    }
}

/// A place mail is kept: a system folder, one of the person's folders, or a label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The SDK's local ID, for [`OpenAccount::messages`].
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    /// Proton's colour for it, as `#rrggbb`; system places have none. A folder's is the colour it is shown in, as
    /// the SDK gives it (none while folder colours are off); [`OpenAccount::own_places`] has each folder's own.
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
        let settings = mail_common::models::MailSettings::get_or_default(&tether).await;
        let folder_colours = FolderColours { shown: settings.enable_folder_color, inherited: settings.inherit_parent_folder_color };
        Ok(Places {
            folder_colours,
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

impl OpenAccount {
    /// The account's places with each folder's own colour, for its editor. The SDK gives a folder the colour it is
    /// shown in (none while folder colours are off, the top folder's with Inherit), and an editor that started from
    /// that would save it over the folder's own (ARCHITECTURE.md, "Using the SDK"). Read from the store, no request.
    pub async fn own_places(&self) -> Result<Places, MailError> {
        let mut places = self.places().await?;
        let tether = self.context().user_stash().connection();
        let mut stack: Vec<&mut Place> = places.folders.iter_mut().collect();
        while let Some(folder) = stack.pop() {
            if let Some(label) = Label::find_by_id(LocalLabelId::from(folder.id), &tether).await.map_err(sdk)? {
                folder.color = Some(label.color.to_string());
            }
            stack.extend(folder.children.iter_mut());
        }
        Ok(places)
    }

    /// The account's own Inbox, Archive, Spam or Trash, where triage moves mail; none for another kind, or before
    /// the SDK has the account's places.
    pub async fn system_place(&self, kind: Kind) -> Result<Option<u64>, MailError> {
        use mail_common::datatypes::SystemLabelId as _;
        use mail_core_api::services::proton::LabelId;
        use mail_core_common::models::{Label, ModelIdExtension as _};
        let remote = match kind {
            Kind::Inbox => LabelId::inbox(),
            Kind::Archive => LabelId::archive(),
            Kind::Spam => LabelId::spam(),
            Kind::Trash => LabelId::trash(),
            _ => return Ok(None),
        };
        let tether = self.context().user_stash().connection();
        Ok(Label::find_by_remote_id(remote, &tether).await.map_err(sdk)?.map(|label| label.id().as_u64()))
    }

    /// What the place `id` is; none for a place the account does not have.
    pub async fn kind_of(&self, id: u64) -> Result<Option<Kind>, MailError> {
        fn find(places: &[Place], id: u64) -> Option<Kind> {
            places.iter().find_map(|place| if place.id == id { Some(place.kind) } else { find(&place.children, id) })
        }
        let places = self.places().await?;
        Ok(find(&places.system, id).or_else(|| find(&places.folders, id)).or_else(|| find(&places.labels, id)))
    }
}

/// Rings when an account's places or their counts change ([`OpenAccount::watch_places`]); a sidebar then reads
/// [`OpenAccount::places`] again, from the store.
pub struct PlacesChanged(mail_stash::stash::WatcherHandle, mail_stash::stash::WatcherHandle);

impl PlacesChanged {
    /// Waits for the next change; changes in a burst ring once.
    pub async fn next(&mut self) {
        // The watchers live as long as the store; they do not hang up while this holds them.
        let places = self.0.receiver.recv_async();
        let settings = self.1.receiver.recv_async();
        futures::pin_mut!(places, settings);
        let _ = futures::future::select(places, settings).await;
        while self.0.receiver.try_recv().is_ok() {}
        while self.1.receiver.try_recv().is_ok() {}
    }
}

impl OpenAccount {
    /// Watches the account's places and their counts, and its folder colour settings, as Proton's apps keep their
    /// sidebars current.
    pub async fn watch_places(&self) -> Result<PlacesChanged, MailError> {
        let watch = mail_common::models::LabelWithCounters::watch(self.context().user_stash()).await.map_err(sdk)?;
        let settings = mail_common::models::MailSettings::watch(self.context().user_stash()).await.map_err(sdk)?;
        Ok(PlacesChanged(watch, settings))
    }
}

/// A system place across the accounts, as the sidebar's top shows it (DESIGN.md, "The sidebar"): "Inbox" over every
/// account's inbox, opening to each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    pub kind: Kind,
    /// Proton's name for it in the first account that has it ("All Mail", or "Almost All Mail" where the account's
    /// setting names it so).
    pub name: String,
    /// The accounts' counts together.
    pub count: u64,
    /// Each account's own place, in the accounts' order.
    pub each: Vec<Each>,
}

/// One account's place in a [`Merged`] place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Each {
    /// The account's place in the list given to [`merged`].
    pub account: usize,
    /// The place's ID in that account, for [`OpenAccount::open_place`].
    pub id: u64,
    pub count: u64,
}

/// The system places merged across accounts, in the sidebar's order (Outbox after Drafts, as the review decided); a
/// kind no account has is left out (Proton's sidebar lists Snoozed, Scheduled and Outbox only while they hold mail), and an
/// account with two places of a kind (Sent and All Sent) gives the one Proton lists first.
pub fn merged(accounts: &[&Places]) -> Vec<Merged> {
    const ORDER: [Kind; 11] = [
        Kind::Inbox,
        Kind::Snoozed,
        Kind::Scheduled,
        Kind::Drafts,
        Kind::Outbox,
        Kind::Sent,
        Kind::Starred,
        Kind::Archive,
        Kind::Spam,
        Kind::Trash,
        Kind::AllMail,
    ];
    ORDER
        .iter()
        .filter_map(|&kind| {
            let found: Vec<(usize, &Place)> = accounts
                .iter()
                .enumerate()
                .filter_map(|(account, places)| places.system.iter().find(|place| place.kind == kind).map(|place| (account, place)))
                .collect();
            let (_, first) = found.first()?;
            Some(Merged {
                kind,
                name: first.name.clone(),
                count: found.iter().map(|(_, place)| place.count).sum(),
                each: found.iter().map(|&(account, place)| Each { account, id: place.id, count: place.count }).collect(),
            })
        })
        .collect()
}

/// Why `name` cannot be the name of a folder or label (`kind` Folder or Label) of the account with `places`, or none
/// if it can: Proton's names are unique within a kind, however the folders nest, and a name needs a letter.
/// `except` is the place being renamed, whose own name is no clash.
pub fn name_problem(places: &Places, kind: Kind, name: &str, except: Option<u64>) -> Option<&'static str> {
    fn taken(list: &[Place], name: &str, except: Option<u64>) -> bool {
        list.iter().any(|place| {
            (Some(place.id) != except && place.name.trim().to_lowercase() == name) || taken(&place.children, name, except)
        })
    }
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return Some("A name is needed");
    }
    let list = if kind == Kind::Label { &places.labels } else { &places.folders };
    taken(list, &name, except).then_some(if kind == Kind::Label { "A label of this name exists" } else { "A folder of this name exists" })
}

/// How deep a folder may be put: inside a folder at the top or one level down, so three levels in all, as the web
/// app's parent picker offers (`MAX_FOLDER_NESTING_LEVEL`, `ParentFolderSelector.tsx`).
pub const PARENT_LEVELS: usize = 2;

/// Why a folder was not put in another: the web app offers only these.
pub const NOT_A_PARENT: &str = "a folder goes inside a folder at the top or one level down, never inside itself";

/// A folder another may be put in: its ID, its name, and how deep it is (0 at the top).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParentChoice {
    pub id: u64,
    pub name: String,
    pub level: usize,
}

/// The folders `folder` may be put in, in the sidebar's order, as the web app's parent picker offers them: those at
/// the top or one level down, never `folder` itself or a folder inside it (which the web app shows dimmed). With no
/// `folder` (a new one), every folder at those levels. "No parent folder" (the top) is always possible besides.
pub fn parent_choices(places: &Places, folder: Option<u64>) -> Vec<ParentChoice> {
    fn walk(list: &[Place], level: usize, folder: Option<u64>, found: &mut Vec<ParentChoice>) {
        for place in list {
            if level >= PARENT_LEVELS || Some(place.id) == folder {
                continue;
            }
            found.push(ParentChoice { id: place.id, name: place.name.clone(), level });
            walk(&place.children, level + 1, folder, found);
        }
    }
    let mut found = Vec::new();
    walk(&places.folders, 0, folder, &mut found);
    found
}

/// The folder `id` is in, if it is in one; none at the top or for a place the account lacks.
pub fn parent_of(places: &Places, id: u64) -> Option<u64> {
    fn find(list: &[Place], parent: Option<u64>, id: u64) -> Option<Option<u64>> {
        list.iter().find_map(|place| if place.id == id { Some(parent) } else { find(&place.children, Some(place.id), id) })
    }
    find(&places.folders, None, id).flatten()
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

/// The palette's colour (`#RRGGBB`) nearest `hex` by distance in RGB: `hex` itself when the palette has it.
pub fn nearest_colour(hex: &str) -> String {
    fn rgb(hex: &str) -> Option<[i32; 3]> {
        let hex = hex.strip_prefix('#')?;
        let value = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
        Some([(value >> 16) as i32 & 255, (value >> 8) as i32 & 255, value as i32 & 255])
    }
    let held = hex.to_uppercase();
    let colours = palette();
    if colours.iter().any(|(_, known)| known.eq_ignore_ascii_case(&held)) {
        return held;
    }
    let Some(want) = rgb(&held) else { return colours[0].1.to_owned() };
    let distance = |known: &str| rgb(known).map_or(i32::MAX, |have| (0..3).map(|at| (have[at] - want[at]).pow(2)).sum());
    colours.iter().min_by_key(|(_, known)| distance(known)).map_or_else(|| colours[0].1.to_owned(), |(_, known)| (*known).to_owned())
}

fn colour(hex: &str) -> Result<WellKnownLabelColor, MailError> {
    WellKnownLabelColor::from_hex_code(&hex.to_uppercase())
        .ok_or_else(|| MailError::Sdk(format!("{hex} is not one of Proton's colours (places::palette)")))
}

/// A folder or label as an edit starts from it.
struct Editable {
    kind: LabelType,
    name: String,
    colour: String,
    parent: Option<u64>,
    notify: bool,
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
        let finished = crate::actions::Finished::new(self.context());
        let queued = queue.queue_action(create).await.map_err(|error| failed::<Create>(&error))?;
        // The SDK keeps the new place's ID to itself; Proton's names are unique within a kind.
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_name_kind(name.to_owned(), kind, &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("the new {name} is not in the store")))?;
        Ok(Created { id: label.id().as_u64(), pending: Pending::new(finished, queued.id, failed::<Create>) })
    }

    /// Waits until Proton has a place just made and mail can be moved or labelled into it, and gives its ID. The SDK
    /// makes a place's counters only from Proton's event telling of it, and moving or labelling mail into a place
    /// with none fails in the store ("Failed to apply destination label"): when that event has not come yet, the
    /// account catches up once, a poll the event loop would make a little later anyway.
    pub async fn made(&self, created: Created, wait: Duration) -> Result<u64, MailError> {
        let id = created.id;
        created.pending.done(wait).await?;
        if !self.counts(id).await? {
            self.catch_up(wait).await?;
            if !self.counts(id).await? {
                return Err(MailError::Sdk("Proton has not told of the new place yet".into()));
            }
        }
        Ok(id)
    }

    /// Whether the SDK keeps counts for the place `id`.
    async fn counts(&self, id: u64) -> Result<bool, MailError> {
        let tether = self.context().user_stash().connection();
        let counter = ConversationCounter::load(LocalLabelId::from(id), &tether).await.map_err(sdk)?;
        Ok(counter.is_some())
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

    /// Renames the folder or label `id`, keeping its colour, its place among the folders and its notifications.
    pub async fn rename_place(&self, id: u64, name: &str) -> Result<Pending, MailError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(MailError::Sdk("a place needs a name".into()));
        }
        let current = self.editable(id).await?;
        self.edit_place(id, current.kind, name, &current.colour, current.parent, current.notify).await
    }

    /// Gives the folder or label `id` one of Proton's colours ([`palette`]), keeping the rest as it is.
    pub async fn recolour_place(&self, id: u64, colour_hex: &str) -> Result<Pending, MailError> {
        let current = self.editable(id).await?;
        self.edit_place(id, current.kind, &current.name, colour_hex, current.parent, current.notify).await
    }

    async fn edit_place(
        &self,
        id: u64,
        kind: LabelType,
        name: &str,
        colour_hex: &str,
        parent: Option<u64>,
        notify: bool,
    ) -> Result<Pending, MailError> {
        match kind {
            LabelType::Folder => self.edit_folder(id, name, colour_hex, parent, notify).await,
            _ => self.edit_label(id, name, colour_hex).await,
        }
    }

    /// What a folder or label is now, from the store, for an edit that changes one thing of it: the SDK's update
    /// takes every field, so the ones left alone are passed as they are. A colour Proton's palette lacks (an older
    /// account's, or another client's) becomes the nearest the palette has ([`nearest_colour`]), so the edit is
    /// still taken, as the SDK's update takes the palette's colours only.
    async fn editable(&self, id: u64) -> Result<Editable, MailError> {
        let tether = self.context().user_stash().connection();
        let label = Label::find_by_id(LocalLabelId::from(id), &tether)
            .await
            .map_err(sdk)?
            .ok_or_else(|| MailError::Sdk(format!("the account has no place {id}")))?;
        if !matches!(label.label_type, LabelType::Folder | LabelType::Label) {
            return Err(MailError::Sdk("only the person's own folders and labels can be edited".into()));
        }
        let colour = nearest_colour(&label.color.to_string());
        Ok(Editable {
            kind: label.label_type,
            name: label.name,
            colour,
            parent: label.local_parent_id.map(|parent| parent.as_u64()),
            notify: label.notify,
        })
    }

    /// Puts the folder `id` inside `parent`, or at the top with none, keeping its name, colour and notifications, as
    /// the web app's folder editor changes its parent (one request). A parent the web app would not offer
    /// ([`parent_choices`]: the folder itself, one inside it, or one too deep) is refused unsent; the parent it has
    /// already asks nothing.
    pub async fn move_folder(&self, id: u64, parent: Option<u64>) -> Result<Option<Pending>, MailError> {
        let current = self.editable(id).await?;
        if current.kind != LabelType::Folder {
            return Err(MailError::Sdk("only a folder goes inside a folder".into()));
        }
        if current.parent == parent {
            return Ok(None);
        }
        let places = self.places().await?;
        if let Some(parent) = parent
            && !parent_choices(&places, Some(id)).iter().any(|choice| choice.id == parent)
        {
            return Err(MailError::Unsupported(NOT_A_PARENT));
        }
        self.edit_folder(id, &current.name, &current.colour, parent, current.notify).await.map(Some)
    }

    /// Saves a folder's or label's editor as the web app's does (`EditLabelModal`, one request): its name, colour
    /// and, for a folder, the one it is in (`parent`, `None` for the top), keeping its notifications. Nothing changed
    /// asks nothing; a parent [`parent_choices`] would not offer is refused unsent.
    pub async fn change_place(&self, id: u64, name: &str, colour_hex: &str, parent: Option<u64>) -> Result<Option<Pending>, MailError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(MailError::Sdk("a place needs a name".into()));
        }
        let current = self.editable(id).await?;
        let parent = if current.kind == LabelType::Folder { parent } else { None };
        if current.name == name && current.colour.eq_ignore_ascii_case(colour_hex) && current.parent == parent {
            return Ok(None);
        }
        if current.parent != parent
            && let Some(parent) = parent
            && !parent_choices(&self.places().await?, Some(id)).iter().any(|choice| choice.id == parent)
        {
            return Err(MailError::Unsupported(NOT_A_PARENT));
        }
        self.edit_place(id, current.kind, name, colour_hex, parent, current.notify).await.map(Some)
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
        let finished = crate::actions::Finished::new(self.context());
        let queued = queue.queue_action(action).await.map_err(|error| failed::<T>(&error))?;
        Ok(Pending::new(finished, queued.id, failed::<T>))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(id: u64, kind: Kind, name: &str, count: u64) -> Place {
        Place { id, name: name.into(), kind, color: None, count, children: Vec::new() }
    }

    fn places(system: Vec<Place>) -> Places {
        Places { system, folders: Vec::new(), labels: Vec::new(), folder_colours: FolderColours::default() }
    }

    #[test]
    fn a_name_is_free_unless_a_place_of_its_kind_has_it() {
        let place = |id, name: &str, kind, children| Place { id, name: name.into(), kind, color: None, count: 0, children };
        let places = Places {
            system: Vec::new(),
            folders: vec![place(1, "Work", Kind::Folder, vec![place(2, "Clients", Kind::Folder, Vec::new())])],
            labels: vec![place(3, "Travel", Kind::Label, Vec::new())],
            folder_colours: FolderColours::default(),
        };
        assert_eq!(name_problem(&places, Kind::Folder, "  ", None), Some("A name is needed"));
        assert!(name_problem(&places, Kind::Folder, " work ", None).is_some(), "case and spaces do not make a new name");
        assert!(name_problem(&places, Kind::Folder, "CLIENTS", None).is_some(), "nor does nesting");
        assert!(name_problem(&places, Kind::Folder, "Clients", Some(2)).is_none(), "a place keeps its own name");
        assert!(name_problem(&places, Kind::Folder, "Travel", None).is_none(), "a label's name is not a folder's");
        assert!(name_problem(&places, Kind::Label, "travel", None).is_some());
        assert!(name_problem(&places, Kind::Label, "Work", None).is_none());
    }

    #[test]
    fn a_colour_off_the_palette_becomes_the_nearest_one() {
        let colours = palette();
        for (_, hex) in &colours {
            assert_eq!(nearest_colour(hex), *hex, "the palette's own colours stay");
            assert_eq!(nearest_colour(&hex.to_lowercase()), *hex, "in either case");
        }
        // One step off the first of them is still that one.
        let first = colours[0].1;
        let last = u32::from_str_radix(&first[1..], 16).expect("hex");
        let off = format!("#{:06x}", if last == 0 { 1 } else { last - 1 });
        assert_eq!(nearest_colour(&off), first, "{off} is one step from {first}");
        assert!(colours.iter().any(|(_, hex)| *hex == nearest_colour("#0000aa")), "any colour finds one");
        assert_eq!(nearest_colour("blue"), colours[0].1, "not a colour: the first");
        assert_eq!(nearest_colour(""), colours[0].1);
    }

    #[test]
    fn system_places_merge_across_accounts_in_the_sidebars_order() {
        let work = places(vec![
            system(1, Kind::Sent, "Sent", 0),
            system(2, Kind::Inbox, "Inbox", 3),
            system(3, Kind::AllMail, "Almost All Mail", 0),
            system(4, Kind::Outbox, "Outbox", 0),
        ]);
        let personal = places(vec![
            system(10, Kind::Inbox, "Inbox", 2),
            system(11, Kind::Sent, "Sent", 0),
            system(12, Kind::Sent, "All Sent", 0),
            system(13, Kind::Snoozed, "Snoozed", 1),
        ]);
        let merged = merged(&[&work, &personal]);
        let kinds: Vec<Kind> = merged.iter().map(|place| place.kind).collect();
        assert_eq!(kinds, [Kind::Inbox, Kind::Snoozed, Kind::Outbox, Kind::Sent, Kind::AllMail], "Outbox follows Drafts, and shows with the accounts that have it");
        assert_eq!(merged[0].count, 5);
        assert_eq!(merged[0].each, [Each { account: 0, id: 2, count: 3 }, Each { account: 1, id: 10, count: 2 }]);
        assert_eq!(merged[1].each, [Each { account: 1, id: 13, count: 1 }], "only the account that has it");
        assert_eq!(merged[2].each, [Each { account: 0, id: 4, count: 0 }], "Outbox, only in the account that has it");
        assert_eq!(merged[3].each[1].id, 11, "the first Sent Proton lists");
        assert_eq!(merged[4].name, "Almost All Mail");
    }
}
