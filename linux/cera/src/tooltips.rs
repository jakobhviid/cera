//! Tooltips whose keys come from the command tables, so a key change cannot leave one behind.

use cera_core::commands::Platform;

/// A title with its key, or the title alone when the command has no key.
fn with_key(title: &str, key: Option<String>) -> String {
    let Some(key) = key else { return title.to_owned() };
    if key.is_empty() {
        return title.to_owned();
    }
    let label = gtk::accelerator_parse(&key)
        .map(|(key, modifiers)| gtk::accelerator_get_label(key, modifiers))
        .unwrap_or_else(|| key.into());
    format!("{title} ({label})")
}

/// A tooltip for a command in the Mail window's table.
pub fn mail(name: &str, title: &str) -> String {
    let key = cera_core::commands::definition(name).and_then(|definition| definition.key(Platform::Linux));
    with_key(title, key)
}

/// A tooltip for a command in the Contacts window's table.
pub fn contacts(name: &str, title: &str) -> String {
    let key = cera_core::contacts_commands::definition(name).and_then(|definition| definition.key(Platform::Linux));
    with_key(title, key)
}

/// A tooltip for a command in the composer's table.
pub fn composer(name: &str, title: &str) -> String {
    let key = cera_core::composer_commands::definition(name).and_then(|definition| definition.key(Platform::Linux));
    with_key(title, key)
}

/// A tooltip for a command in the Calendar window's table.
pub fn calendar(name: &str, title: &str) -> String {
    let key = cera_core::calendar_commands::definition(name).and_then(|definition| definition.key(Platform::Linux));
    with_key(title, key)
}
