//! Updates on the Mac (docs/design/mac-process-model.md, 7, "Sparkle"; ARCHITECTURE.md, "Updates with Sparkle"): what
//! the core decides of them, Sparkle in the core process doing the rest. Sparkle reads the feed, checks an update's
//! signature, downloads it and replaces the bundle tree; the core says an update found (a notice in the apps' windows
//! and a row in the menu bar item, with the same words), chooses the feed's channels from Get Beta Versions, decides
//! that setting's default the first time the feed is read, and restarts every app as the new version by the rules of
//! [`crate::update_restart`] (`remote::Process::restart_for_update`).
//!
//! Linux has no updater of its own: Homebrew, the Flatpak and the tarball replace Cera (ARCHITECTURE.md, "Restarting
//! for an update"), so nothing here runs there.

/// The apps' act and the core's own command that shows Sparkle's window: the app menu's Check for Updates…, and the
/// notice's and the menu bar item's Update Cera…, which show the update found.
pub const CHECK_FOR_UPDATES: &str = "check-for-updates";

/// The app menu's item, as Sparkle and macOS apps name it.
pub const CHECK_TITLE: &str = "Check for Updates…";

/// The notice's button and the menu bar item's row, once an update is found.
pub const UPDATE_TITLE: &str = "Update Cera…";

/// Sparkle's channel of the feed's betas (`site/build.py`): a beta's item carries it, a release's none.
pub const BETA_CHANNEL: &str = "beta";

/// An update Sparkle found and has not installed: its version and build number, as the feed's item says them
/// (`sparkle:shortVersionString`, `sparkle:version`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub version: String,
    pub build: String,
}

impl Found {
    /// The update's version as About and Sparkle's window show one: `0.2.0 (build 202701051230)`.
    pub fn shown(&self) -> String {
        if self.build.is_empty() || self.build == self.version {
            self.version.clone()
        } else {
            format!("{} (build {})", self.version, self.build)
        }
    }

    /// The notice's words in the apps' windows.
    pub fn words(&self) -> String {
        format!("Cera {} is available.", self.shown())
    }
}

/// The feed's channels this Mac takes besides its releases: the betas where Get Beta Versions is on.
pub fn channels(get_beta_versions: Option<bool>) -> Vec<String> {
    if get_beta_versions == Some(true) { vec![BETA_CHANNEL.to_owned()] } else { Vec::new() }
}

/// Get Beta Versions' default for a build numbered `running`, the feed's newest release numbered `newest_release`
/// (none where the feed has no release yet): on only where the build running is newer, as a beta's tester's is. One
/// build goes to beta and then to stable unchanged (AGENTS.md, "Versioning"), so the disk image cannot know which
/// channel it came from; this is decided once and kept.
pub fn beta_by_default(running: &str, newest_release: Option<&str>) -> bool {
    match newest_release {
        None => true,
        Some(newest) => newer(running, newest),
    }
}

/// The newest release's build number among a feed's items, each its build number and its channel: those on no
/// channel.
pub fn newest_release<'a>(items: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Option<&'a str> {
    items.into_iter().filter(|(_, channel)| channel.is_none()).map(|(build, _)| build).reduce(|a, b| if newer(b, a) { b } else { a })
}

/// Whether the build number `a` is newer than `b`: both the build's UTC time to the minute (`202612261800`), compared
/// as numbers; a number that is not one sorts below one that is.
fn newer(a: &str, b: &str) -> bool {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => a > b,
        (Ok(_), Err(_)) => true,
        (Err(_), Ok(_)) => false,
        (Err(_), Err(_)) => a > b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_said_with_its_build_beside_its_version() {
        let found = Found { version: "0.2.0".into(), build: "202701051230".into() };
        assert_eq!(found.shown(), "0.2.0 (build 202701051230)");
        assert_eq!(found.words(), "Cera 0.2.0 (build 202701051230) is available.");
        assert_eq!(Found { version: "0.2.0".into(), build: String::new() }.shown(), "0.2.0");
    }

    #[test]
    fn betas_are_taken_only_where_get_beta_versions_is_on() {
        assert_eq!(channels(Some(true)), ["beta"]);
        assert!(channels(Some(false)).is_empty());
        assert!(channels(None).is_empty(), "undecided, the releases alone until the feed is read");
    }

    #[test]
    fn a_build_newer_than_the_newest_release_is_a_beta_testers_and_takes_betas() {
        let feed = [("202612261800", None), ("202701051230", Some("beta")), ("202612201000", None)];
        let newest = newest_release(feed);
        assert_eq!(newest, Some("202612261800"), "the betas are not releases");
        assert!(beta_by_default("202701051230", newest), "a beta installed: on");
        assert!(!beta_by_default("202612261800", newest), "the release installed: off");
        assert!(!beta_by_default("202612201000", newest), "an older release: off");
        assert!(beta_by_default("202612261800", None), "no release yet: every build is a beta");
        assert!(!beta_by_default("dev", Some("202612261800")), "a number beats what is not one");
    }
}
