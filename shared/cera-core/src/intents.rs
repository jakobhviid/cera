//! The Mac's Shortcuts and Focus: the table of intents and their words is in `cera_wire::intents`, where the apps' client
//! reads it; the tests here hold it to the command tables and to the Swift sources, which carry each intent's title and
//! description as literals (the build reads them).

pub use cera_wire::intents::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_types_are_each_once() {
        for (at, intent) in INTENTS.iter().enumerate() {
            assert!(INTENTS[..at].iter().all(|other| other.name != intent.name && other.type_name != intent.type_name), "{}", intent.name);
            assert!(!intent.title.is_empty() && !intent.description.is_empty() && !intent.done.is_empty());
            assert!(!intent.description.contains('\u{2014}') && !intent.done.contains('\u{2014}'), "no em-dashes");
        }
    }

    #[test]
    fn a_new_thing_is_titled_as_its_command() {
        let title = |name: &str| match name {
            "new-message" => crate::commands::definition("new-message").map(|definition| definition.title.to_owned()),
            "new-event" => crate::calendar_commands::definition("new-event").and_then(|definition| definition.shortcut_title()),
            "new-contact" => crate::contacts_commands::definition("new-contact").and_then(|definition| definition.shortcut_title()),
            _ => None,
        };
        for name in ["new-message", "new-event", "new-contact"] {
            assert_eq!(title(name).as_deref(), find(name).map(|intent| intent.title), "{name}");
        }
    }

    /// The Swift sources carry each intent's metadata as literals (the build reads them); each is the core's.
    #[test]
    fn the_swift_sources_say_what_the_core_says() {
        let mac = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mac");
        for intent in INTENTS {
            let folder = match intent.app {
                "mail" => "Mail",
                "calendar" => "Calendar",
                _ => "Contacts",
            };
            let dir = mac.join(folder).join("Intents");
            let mut source = String::new();
            for file in std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())).flatten() {
                if file.path().extension().is_some_and(|extension| extension == "swift") {
                    source.push_str(&std::fs::read_to_string(file.path()).expect("a Swift file"));
                }
            }
            let at = source.find(&format!("struct {}", intent.type_name)).unwrap_or_else(|| panic!("no struct {} in {}", intent.type_name, dir.display()));
            let body = &source[at..];
            let body = &body[..body.find("\n}\n").unwrap_or(body.len())];
            assert!(body.contains(&format!("static let title: LocalizedStringResource = \"{}\"", intent.title)), "{}'s title", intent.name);
            assert!(body.contains(&format!("static let description = IntentDescription(\"{}\")", intent.description)), "{}'s description", intent.name);
        }
    }
}
