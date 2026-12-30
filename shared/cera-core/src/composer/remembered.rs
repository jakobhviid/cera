//! What the composer remembers across composers and runs (DESIGN.md, "The composer"): whether the format bar shows
//! in a new composer, as "Aa" was last left (hidden at first), and the spelling language the person chose in its menu,
//! none while the system's is used. Views of Cera's own ("What Cera may keep itself"), in [`FILE`] in the platform's
//! data folder; read afresh on each call, so every composer and window sees the last change.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The file's name in the data folder.
pub const FILE: &str = "composer.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remembered {
    #[serde(default)]
    pub format_bar: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spelling_language: Option<String>,
}

/// What the composer remembered in the data folder `data`, or nothing yet.
pub fn remembered(data: Option<&Path>) -> Remembered {
    data.and_then(|data| std::fs::read(data.join(FILE)).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Remembers what `change` changes of it, in the data folder `data` (none keeps nothing).
pub fn remember(data: Option<&Path>, change: impl FnOnce(&mut Remembered)) {
    let Some(data) = data else { return };
    let mut kept = remembered(Some(data));
    change(&mut kept);
    if let Ok(bytes) = serde_json::to_vec_pretty(&kept) {
        let _ = std::fs::create_dir_all(data);
        let _ = std::fs::write(data.join(FILE), bytes);
    }
}

/// The language a choice in the composer's spelling menu keeps: none when it is the system's own.
pub fn spelling_kept(chosen: Option<String>, system: Option<String>) -> Option<String> {
    if chosen == system { None } else { chosen }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_composer_remembers_the_format_bar_and_the_language() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(remembered(Some(folder.path())), Remembered::default(), "hidden at first, the system's language");
        remember(Some(folder.path()), |kept| kept.format_bar = true);
        remember(Some(folder.path()), |kept| kept.spelling_language = spelling_kept(Some("da".into()), Some("en_GB".into())));
        assert_eq!(remembered(Some(folder.path())), Remembered { format_bar: true, spelling_language: Some("da".into()) });
        assert_eq!(spelling_kept(Some("en_GB".into()), Some("en_GB".into())), None, "the system's own is not kept");
        remember(None, |kept| kept.format_bar = false);
    }
}
