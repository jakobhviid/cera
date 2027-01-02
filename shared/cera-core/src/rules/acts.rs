//! What a Folders and Labels form does at Proton and at the store, for the apps that hold it themselves: the Mac's
//! core process ([`crate::remote`]'s rules) and GNOME's Preferences, which has the account in its own process and draws
//! the same rows ([`Form::rows`](super::Form::rows)). One request for each act, exactly as the sidebar's menus make it
//! (`tests/core/mac_places.rs`, `tests/core/requests.rs`): the form is read from the store, a switch asks for a value
//! that differs, Save is one request, Delete one. What an act did comes back as words, or as what still waits for
//! Proton's answer, for the caller to hand on (the Mac's `Ran`, GNOME's `Host::hear`).

use std::sync::Arc;

use cera_wire::messages::Value;

use super::places;
use crate::actions::Pending;
use crate::commands::Platform;
use crate::core::OpenAccount;
use crate::places::Kind as PlaceKind;

/// What an act came to: done, with what waits for Proton's answer, or refused in words.
pub struct Acted {
    pub result: Result<(), String>,
    pub pending: Vec<Pending>,
}

impl Acted {
    pub fn done() -> Self {
        Self { result: Ok(()), pending: Vec::new() }
    }

    pub fn refused(words: impl Into<String>) -> Self {
        Self { result: Err(words.into()), pending: Vec::new() }
    }

    fn waiting(pending: Vec<Pending>) -> Self {
        Self { result: Ok(()), pending }
    }

    /// A change of a control the form keeps itself: done, or refused in the form's words.
    pub fn of(result: Result<(), String>) -> Self {
        Self { result, pending: Vec::new() }
    }
}

/// The account's folders and labels and whether its folders are coloured, from the store (no request), in `platform`'s
/// spelling.
pub async fn read_folders(open: &Arc<OpenAccount>, platform: Platform) -> Result<places::List, String> {
    let (use_colours, inherit) = open.folder_colours().await;
    let places = open.own_places().await.map_err(|error| places::not_read_words(&error.to_string()))?;
    Ok(places::List { places, use_colours, inherit, platform })
}

/// The editor of the folder or label `id`, or of a new one of `kind`, from the store (no request).
pub async fn read_editor(open: &Arc<OpenAccount>, id: Option<u64>, kind: PlaceKind, platform: Platform) -> Result<places::Editor, String> {
    let all = open.own_places().await.map_err(|error| places::not_read_words(&error.to_string()))?;
    let Some(id) = id else { return Ok(places::Editor::new(kind, all, platform)) };
    fn find(list: &[crate::places::Place], id: u64) -> Option<&crate::places::Place> {
        list.iter().find_map(|place| if place.id == id { Some(place) } else { find(&place.children, id) })
    }
    let place = find(&all.folders, id).or_else(|| find(&all.labels, id)).cloned().ok_or("That folder or label is gone.")?;
    let messages = open.messages_in(id).await.unwrap_or(0);
    Ok(places::Editor::of(&place, all, messages, platform))
}

/// Use Folder Colours or Inherit Colour from Parent Folder: one request for a value that differs, none for the value it
/// has; the form shows what is kept, so a refusal leaves the switch as it was.
pub async fn folders_change(list: &mut places::List, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Acted {
    let (inherit, on) = match places::List::switch_of(key, value) {
        Ok(found) => found,
        Err(words) => return Acted::refused(words),
    };
    match open.set_folder_colour(inherit, on).await {
        Ok(()) => {
            if let Ok(read) = read_folders(open, list.platform).await {
                *list = read;
            }
            Acted::done()
        }
        Err(error) => Acted::refused(places::not_changed_words(&error.to_string())),
    }
}

/// Save, or Delete, of a folder's or label's editor: one request each; any other key is a control the editor keeps.
pub async fn place_change(editor: &mut places::Editor, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Acted {
    match key {
        "save" => {
            if let Some(problem) = editor.problem() {
                return Acted::refused(problem);
            }
            let (name, hex) = (editor.name.trim().to_owned(), editor.colour_hex());
            let label = editor.kind == PlaceKind::Label;
            let saved = match editor.id {
                Some(id) => open.change_place(id, &name, &hex, editor.parent).await.map(|pending| pending.into_iter().collect::<Vec<_>>()),
                None if label => open.create_label(&name, &hex).await.map(|created| vec![created.pending]),
                None => open.create_folder(&name, &hex, editor.parent, true).await.map(|created| vec![created.pending]),
            };
            match saved {
                Ok(pending) => Acted::waiting(pending),
                Err(error) => Acted::refused(places::not_saved_words(&error.to_string())),
            }
        }
        "delete" => {
            let Some(id) = editor.id else { return Acted::refused("Nothing to delete.") };
            match open.delete_place(id).await {
                Ok(pending) => Acted::waiting(vec![pending]),
                Err(error) => Acted::refused(places::not_deleted_words(&error.to_string())),
            }
        }
        other => Acted::of(editor.set(other, value)),
    }
}
