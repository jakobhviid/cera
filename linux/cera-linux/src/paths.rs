//! Where Cera keeps its files: the XDG folders, named for the app (`cera`, or `cera-dev-build` for a build of one's own,
//! so it never opens an installed Cera's stores, nor `cera-dev`'s, the command line's).

use std::path::PathBuf;

use cera_core::core::Paths;

const FOLDER: &str = if cfg!(debug_assertions) { "cera-dev-build" } else { "cera" };

/// The folders, from `XDG_DATA_HOME` and `XDG_CACHE_HOME` or their defaults under the home folder.
pub fn paths() -> Option<Paths> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let xdg = |name: &str, fallback: &str| {
        std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(fallback))
    };
    Some(Paths { data: xdg("XDG_DATA_HOME", ".local/share").join(FOLDER), cache: xdg("XDG_CACHE_HOME", ".cache").join(FOLDER) })
}

/// The user's folder of launcher entries (`$XDG_DATA_HOME/applications`).
pub fn applications_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(".local/share"));
    Some(data.join("applications"))
}
