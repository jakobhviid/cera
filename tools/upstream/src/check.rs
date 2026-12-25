//! Holds `third_party/upstream.toml` to the tree, so the record of what Cera took stays true.

use std::path::{Path, PathBuf};

use crate::git::Git;
use crate::manifest::{Manifest, within};

/// Folders under which Cera's own files are looked through for citations.
const LOOKED_THROUGH: [&str; 3] = ["shared", "tools", "apps"];
const SKIPPED: [&str; 4] = ["target", "node_modules", ".git", ".build"];
/// This tool, which names sources without taking from them.
const ITSELF: &str = "tools/upstream";
const EXTENSIONS: [&str; 8] = ["rs", "mjs", "js", "ts", "swift", "kt", "c", "h"];

/// What is wrong with the record, offline: an empty list when nothing is.
pub fn check(root: &Path, manifest: &Manifest) -> Vec<String> {
    let mut problems = Vec::new();
    for entry in &manifest.uses {
        if !root.join(&entry.cera).exists() {
            problems.push(format!("{} (a use of {}) is not in Cera", entry.cera, entry.source));
        }
    }
    for (key, source) in &manifest.sources {
        if let Some(vendored) = &source.vendored {
            let copy = root.join(&vendored.copy);
            for taken in &vendored.taken {
                if !copy.join(taken).exists() {
                    problems.push(format!("{key}: {taken} is taken but not in {}", vendored.copy));
                }
            }
            if !root.join(&vendored.patches).is_dir() {
                problems.push(format!("{key}: no patches folder {}", vendored.patches));
            }
            for entry in manifest.uses_of(key) {
                for path in &entry.paths {
                    if !copy.join(path).exists() {
                        problems.push(format!("{}: {path} is not in {}", entry.cera, vendored.copy));
                    }
                    if !vendored.taken.iter().any(|taken| within(path, taken)) {
                        problems.push(format!("{}: {path} is outside what {key} takes", entry.cera));
                    }
                }
            }
        }
        if let Some(word) = &source.cited_as {
            for file in files_citing(root, word) {
                let relative = file.strip_prefix(root).unwrap_or(&file).to_string_lossy().replace('\\', "/");
                let recorded = manifest.uses_of(key).any(|entry| within(&relative, &entry.cera));
                if !recorded {
                    problems.push(format!("{relative} cites {word} but is not recorded under a use of {key}"));
                }
            }
        }
    }
    problems
}

/// What is wrong with the record against the clones: every path of every use at the recorded revision. A source
/// whose clone is missing is reported as such.
pub fn check_clones(root: &Path, manifest: &Manifest) -> Vec<String> {
    let mut problems = Vec::new();
    for (key, source) in &manifest.sources {
        let clone = root.join(&source.clone);
        if !clone.is_dir() {
            problems.push(format!("{key}: no clone at {}", source.clone));
            continue;
        }
        let git = Git::new(clone);
        let revision = match git.resolve(&source.revision) {
            Ok(revision) => revision,
            Err(error) => {
                problems.push(format!("{key}: {error}"));
                continue;
            }
        };
        for entry in manifest.uses_of(key) {
            for path in &entry.paths {
                if !git.exists(&revision, path) {
                    problems.push(format!("{}: {path} is not in {key} at {}", entry.cera, source.revision));
                }
            }
        }
    }
    problems
}

fn files_citing(root: &Path, word: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders: Vec<PathBuf> = LOOKED_THROUGH.iter().map(|folder| root.join(folder)).collect();
    let itself = root.join(ITSELF);
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !SKIPPED.contains(&name.as_str()) && path != itself {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|extension| EXTENSIONS.iter().any(|known| extension == *known))
                && std::fs::read_to_string(&path).is_ok_and(|text| text.contains(word))
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}
