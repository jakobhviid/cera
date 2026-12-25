//! Following Proton's changes (third_party/README.md): what Cera took from Proton is recorded in
//! `third_party/upstream.toml`, by source, revision and the part of Cera that uses it. From that this crate tells
//! two revisions apart, lists what changed under each use, checks Cera's patches on the new revision, and keeps the
//! record true to the tree.

pub mod check;
pub mod git;
pub mod manifest;
pub mod report;

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("third_party/upstream.toml: {0}")]
    Manifest(String),
    #[error("git {args}: {message}")]
    Git { args: String, message: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub const MANIFEST: &str = "third_party/upstream.toml";

/// Cera's root: the nearest folder up from `start` with the manifest.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find(|folder| folder.join(MANIFEST).is_file()).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The record of what Cera took from Proton is true to the tree (part of the gate).
    #[test]
    fn cera_own_record_is_true() {
        let root = find_root(Path::new(env!("CARGO_MANIFEST_DIR"))).expect("Cera's root");
        let text = std::fs::read_to_string(root.join(MANIFEST)).unwrap();
        let manifest = manifest::Manifest::parse(&text).unwrap();
        let problems = check::check(&root, &manifest);
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
