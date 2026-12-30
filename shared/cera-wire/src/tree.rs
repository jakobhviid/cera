//! Where the Mac's bundle tree runs from, and what Cera does there (docs/design/mac-process-model.md, 3 and 7): its
//! processes check each other's code, and Security reads the other's bundle from disk, which the sandbox allows in
//! `/Applications` alone (measured, 8A). So Cera runs from `/Applications` (or a folder in it) and nowhere else: a
//! tree run from a place that goes away (Gatekeeper's translocation of a downloaded copy, the disk image) or from
//! anywhere else starts no core, the core started there ends at once, and each app says Move to Applications. The
//! core and the apps both ask [`placement`]; the platform gives the facts (the tree's path, its volume read-only).

use serde::{Deserialize, Serialize};

/// Where a tree runs from, for what Cera does there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    /// In `/Applications`: the core starts and the apps connect.
    Applications,
    /// A place that goes away: translocated by Gatekeeper, or a read-only volume such as the disk image.
    Transient,
    /// Anywhere else (the home folder's Applications, Downloads).
    Elsewhere,
}

/// Where the tree at `path` runs from, its volume read-only or not.
pub fn placement(path: &str, read_only: bool) -> Placement {
    if read_only || path.contains("/AppTranslocation/") {
        return Placement::Transient;
    }
    let path = path.trim_end_matches('/');
    match path.strip_prefix("/Applications/") {
        Some(rest) if !rest.is_empty() && !rest.split('/').any(|part| part == ".." || part.is_empty()) => Placement::Applications,
        _ => Placement::Elsewhere,
    }
}

/// The page's words where the tree is not in `/Applications`: its heading, naming the app (`Cera Mail`), and its line.
pub fn move_words(placement: Placement, app: &str) -> Option<(String, &'static str)> {
    let words = match placement {
        Placement::Applications => return None,
        Placement::Transient => {
            "It is running from the disk image or a place macOS keeps for a download, which goes away, so Cera has not started. Drag it into the Applications folder and open it from there."
        }
        Placement::Elsewhere => {
            "Cera runs from the Applications folder, where its parts can check each other. Move it there and open it again."
        }
    };
    Some((format!("Move {app} to Applications"), words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cera_runs_from_applications_alone() {
        assert_eq!(placement("/Applications/Cera Mail.app", false), Placement::Applications);
        assert_eq!(placement("/Applications/Mail/Cera Mail Dev.app/", false), Placement::Applications);
        for elsewhere in ["/Users/a/Applications/Cera Mail.app", "/Users/a/Downloads/Cera Mail.app", "/Applications", "/Applications/../tmp/Cera Mail.app"] {
            assert_eq!(placement(elsewhere, false), Placement::Elsewhere, "{elsewhere}");
        }
        assert_eq!(placement("/private/var/folders/x/T/AppTranslocation/ABC/d/Cera Mail.app", false), Placement::Transient);
        assert_eq!(placement("/Volumes/Cera/Cera Mail.app", true), Placement::Transient, "the disk image");
        assert_eq!(move_words(Placement::Elsewhere, "Cera Mail Dev").expect("words").0, "Move Cera Mail Dev to Applications");
        assert!(move_words(Placement::Applications, "Cera Mail").is_none());
    }
}
