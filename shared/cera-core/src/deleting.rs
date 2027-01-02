//! Which acts delete (DESIGN.md, "Delete actions are red", maintainer, 2027-01-02, D-0135): Move to Trash, Delete,
//! Delete Forever, Remove and Discard. The core names them here, once, for the rows and commands of every window, so
//! GNOME and the Mac draw the same acts as deleting: on GNOME the button or icon grey at rest and libadwaita's
//! destructive red on hover and keyboard focus, as Discard Draft has been drawn since 2026-12-30; on the Mac in the
//! menu's destructive style and a swipe action red. It is not "asks first" (`goto::Row::destructive`, a question's red
//! confirm button for what cannot be undone): Move to Trash asks nothing and is undone from its toast, and is named
//! here all the same.

/// The commands and acts that delete, by the name their row and their command table give them (`cmd:<name>` without
/// the prefix, or an event card's `act:<name>`).
pub const ACTS: &[&str] = &[
    // Mail: Move to Trash (Delete) and Delete Forever.
    "trash",
    "delete-forever",
    // Calendar: an event, and an invitation taken off the person's calendar.
    "delete-event",
    "act:delete",
    "act:remove",
    // Contacts: contacts and a group.
    "delete-contacts",
    "delete-group",
    // The composer's Discard Draft.
    "delete-draft",
];

/// Whether the command or act `name` (with or without its `cmd:` prefix) deletes.
pub fn deletes(name: &str) -> bool {
    ACTS.contains(&name.strip_prefix("cmd:").unwrap_or(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command the windows' tables name here exists, and every command whose title says it deletes is named: a
    /// new Delete in a table cannot go grey like any other act.
    #[test]
    fn every_command_that_deletes_is_named_and_every_name_is_a_command() {
        let mut found: Vec<String> = Vec::new();
        for definition in crate::commands::COMMANDS {
            found.push(definition.name.to_owned());
        }
        for definition in crate::calendar_commands::COMMANDS {
            found.push(definition.name.to_owned());
        }
        for definition in crate::contacts_commands::COMMANDS {
            found.push(definition.name.to_owned());
        }
        for definition in crate::composer_commands::COMMANDS {
            found.push(definition.name.to_owned());
        }
        for name in ACTS.iter().filter(|name| !name.starts_with("act:")) {
            assert!(found.iter().any(|known| known == name), "{name} is in no command table");
        }
        // The names whose verb is one of the five, read from the command names: delete-..., trash.
        for name in &found {
            let verb = name == "trash" || name.starts_with("delete-");
            assert_eq!(deletes(name), verb, "{name}");
        }
    }

    #[test]
    fn a_row_id_is_read_as_its_command() {
        assert!(deletes("cmd:trash") && deletes("cmd:delete-forever") && deletes("act:remove"));
        assert!(!deletes("cmd:archive") && !deletes("cmd:mark-read") && !deletes("cmd:remove-formatting"));
    }
}
