//! The few git operations a report needs, run with the `git` command on a clone. Clones may be shallow and partial
//! (`--filter=blob:none`): a revision missing from one is fetched alone, and file contents come as asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;

/// How alike, in percent, a file added under the same name must be to one that went, to count as where it moved.
/// Lower than git's own 50%, as the same name already says much: Proton's `fontFace.ts` moved at 20% alike, having
/// taken in more code on the way.
pub const MOVED_IF_ALIKE: u8 = 20;

pub struct Git {
    dir: PathBuf,
}

/// One file changed between two revisions.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Change {
    /// `A`dded, `M`odified, `D`eleted, `R` for moved (see [`Self::moved_to`]), or another of
    /// `git diff --name-status`'s letters.
    pub status: char,
    pub path: String,
    /// Where a file Cera records went, when Proton moved it: changing the record's path is part of the update.
    pub moved_to: Option<String>,
    /// How alike a moved file is to where it went, in percent, as git judges it.
    pub alike: Option<u8>,
}

impl Change {
    pub fn new(status: char, path: impl Into<String>) -> Self {
        Self { status, path: path.into(), moved_to: None, alike: None }
    }

    /// The change as a checklist names it: `M a.ts`, or `R old.ts → new.ts` for a move, with how alike the two
    /// are when they differ much.
    pub fn label(&self) -> String {
        match (&self.moved_to, self.alike) {
            (Some(to), Some(alike)) if alike < 90 => format!("{} {} → {to} ({alike}% alike)", self.status, self.path),
            (Some(to), _) => format!("{} {} → {to}", self.status, self.path),
            (None, _) => format!("{} {}", self.status, self.path),
        }
    }
}

impl Git {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn run(&self, args: &[&str]) -> Result<String, Error> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.dir)
            .args(args)
            .output()
            .map_err(|error| Error::Git { args: args.join(" "), message: error.to_string() })?;
        if !output.status.success() {
            return Err(Error::Git {
                args: args.join(" "),
                message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn has_commit(&self, revision: &str) -> bool {
        self.run(&["cat-file", "-e", &format!("{revision}^{{commit}}")]).is_ok()
    }

    /// The commit `revision` names, fetched from `origin` if the clone lacks it. `HEAD` with nothing local means
    /// the remote's default branch.
    pub fn resolve(&self, revision: &str) -> Result<String, Error> {
        if !self.has_commit(revision) {
            self.run(&["fetch", "--quiet", "--filter=blob:none", "--depth=1", "origin", revision])?;
            return Ok(self.run(&["rev-parse", "FETCH_HEAD^{commit}"])?.trim().to_owned());
        }
        Ok(self.run(&["rev-parse", &format!("{revision}^{{commit}}")])?.trim().to_owned())
    }

    /// The remote's newest revision on its default branch.
    pub fn newest(&self) -> Result<String, Error> {
        self.run(&["fetch", "--quiet", "--filter=blob:none", "--depth=1", "origin", "HEAD"])?;
        Ok(self.run(&["rev-parse", "FETCH_HEAD^{commit}"])?.trim().to_owned())
    }

    /// The tags on a revision, such as `proton-calendar@5.0.149.0`, to tell versions apart.
    pub fn tags_at(&self, revision: &str) -> Vec<String> {
        self.run(&["tag", "--points-at", revision])
            .map(|tags| tags.lines().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// A revision's commit date, as `2026-06-24`.
    pub fn date(&self, revision: &str) -> String {
        self.run(&["log", "-1", "--format=%cs", revision]).map(|date| date.trim().to_owned()).unwrap_or_default()
    }

    /// The files changed under `paths` from one revision to the other. A file that went is followed to where it
    /// moved, if it did (see [`Self::moves`]).
    pub fn changes(&self, from: &str, to: &str, paths: &[String]) -> Result<Vec<Change>, Error> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec!["diff", "--no-renames", "--name-status", from, to, "--"];
        args.extend(paths.iter().map(String::as_str));
        let listed = self.run(&args)?;
        let mut changes: Vec<Change> = listed
            .lines()
            .filter_map(|line| {
                let (status, path) = line.split_once('\t')?;
                Some(Change::new(status.chars().next()?, path))
            })
            .collect();
        let gone: Vec<String> =
            changes.iter().filter(|change| change.status == 'D').map(|change| change.path.clone()).collect();
        if !gone.is_empty() {
            let moves = self.moves(from, to, &gone)?;
            for change in &mut changes {
                if let Some((to, alike)) = moves.get(&change.path) {
                    change.status = 'R';
                    change.moved_to = Some(to.clone());
                    change.alike = Some(*alike);
                }
            }
        }
        changes.sort();
        Ok(changes)
    }

    /// Where files that went from `from` to `to` moved, and how alike they stayed: for each, the files added under
    /// the same name are offered to git's rename detection, which pairs them when their contents are at least
    /// [`MOVED_IF_ALIKE`] alike. Proton moves code between packages often, and without this a move reads as a
    /// deletion plus a whole new file. A file moved under another name is not found: it stays a deletion.
    pub fn moves(&self, from: &str, to: &str, gone: &[String]) -> Result<BTreeMap<String, (String, u8)>, Error> {
        let before = self.files(from)?;
        let mut added: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        let after = self.files(to)?;
        for path in after.iter().filter(|path| !before.contains(*path)) {
            added.entry(file_name(path)).or_default().push(path.clone());
        }
        let mut moves = BTreeMap::new();
        for path in gone {
            let mut candidates: Vec<String> = added.get(file_name(path)).cloned().unwrap_or_default();
            // A folder's `index.ts` becoming a file of the folder's name, or the other way.
            candidates.extend(index_counterpart(path).filter(|other| after.contains(other) && !before.contains(other)));
            if candidates.is_empty() {
                continue;
            }
            let threshold = format!("-M{MOVED_IF_ALIKE}%");
            let mut args = vec!["diff", threshold.as_str(), "--name-status", from, to, "--", path.as_str()];
            args.extend(candidates.iter().map(String::as_str));
            for line in self.run(&args)?.lines() {
                let mut fields = line.split('\t');
                if let (Some(status), Some(old), Some(new)) = (fields.next(), fields.next(), fields.next())
                    && let Some(alike) = status.strip_prefix('R')
                    && old == path
                {
                    moves.insert(path.clone(), (new.to_owned(), alike.parse().unwrap_or(0)));
                }
            }
        }
        Ok(moves)
    }

    /// The change itself under `paths`. Moves are followed when both ends are among `paths`, so a moved file shows
    /// only what changed in it.
    pub fn diff(&self, from: &str, to: &str, paths: &[String]) -> Result<String, Error> {
        let threshold = format!("-M{MOVED_IF_ALIKE}%");
        let mut args = vec!["diff", threshold.as_str(), from, to, "--"];
        args.extend(paths.iter().map(String::as_str));
        self.run(&args)
    }

    /// A file at a revision, if it is there.
    pub fn show(&self, revision: &str, path: &str) -> Option<String> {
        self.run(&["show", &format!("{revision}:{path}")]).ok()
    }

    /// The files under `folder` at `revision` that define (`pub struct Name`, `pub fn name`, …) any of `names`.
    pub fn defining(&self, revision: &str, folder: &str, names: &BTreeSet<String>) -> Result<Vec<String>, Error> {
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let names = names.iter().cloned().collect::<Vec<_>>().join("|");
        let pattern = format!(
            r"\bpub(\([a-z:]+\))? +((async|unsafe|const|extern) +)*(struct|enum|trait|type|fn|const|static|macro_rules!) +({names})\b"
        );
        match self.run(&["grep", "-l", "-E", &pattern, revision, "--", folder]) {
            Ok(listed) => Ok(listed
                .lines()
                .map(|line| line.strip_prefix(&format!("{revision}:")).unwrap_or(line).to_owned())
                .collect()),
            // `git grep` ends with 1 and says nothing when nothing matches.
            Err(Error::Git { message, .. }) if message.is_empty() => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// Every file at a revision, by path.
    pub fn files(&self, revision: &str) -> Result<BTreeSet<String>, Error> {
        Ok(self.run(&["ls-tree", "-r", "--name-only", revision])?.lines().map(str::to_owned).collect())
    }

    /// Whether a path is at a revision.
    pub fn exists(&self, revision: &str, path: &str) -> bool {
        self.run(&["cat-file", "-e", &format!("{revision}:{path}")]).is_ok()
    }

    /// Writes `paths` at `revision` into `into`, a folder made empty first, as `git archive` gives them.
    pub fn export(&self, revision: &str, paths: &[String], into: &Path) -> Result<(), Error> {
        if into.exists() {
            std::fs::remove_dir_all(into)?;
        }
        std::fs::create_dir_all(into)?;
        let archive = into.join(".archive.tar");
        let mut args = vec!["archive".to_owned(), "--output".to_owned(), archive.display().to_string(), revision.to_owned()];
        args.extend(paths.iter().cloned());
        self.run(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
        let status = Command::new("tar").arg("-x").arg("-f").arg(&archive).arg("-C").arg(into).status()?;
        std::fs::remove_file(&archive)?;
        if !status.success() {
            return Err(Error::Git { args: "tar -x".into(), message: format!("tar ended with {status}") });
        }
        // A repository of its own, so `git apply` reads patch paths from here even inside Cera's tree.
        Git::new(into).run(&["init", "--quiet"]).map(|_| ())
    }

    /// Applies a patch in this folder (one [`Self::export`] made). The error is git's.
    pub fn apply(&self, patch: &Path) -> Result<(), Error> {
        let patch = std::path::absolute(patch)?;
        self.run(&["apply", &patch.display().to_string()]).map(|_| ())
    }
}

/// `a/b/index.ts` for `a/b.ts`, and `a/b.ts` for `a/b/index.ts` (any of the script endings).
fn index_counterpart(path: &str) -> Option<String> {
    let (stem, ending) = path.rsplit_once('.')?;
    if !["ts", "tsx", "js", "jsx"].contains(&ending) {
        return None;
    }
    match stem.strip_suffix("/index") {
        Some(folder) => Some(format!("{folder}.{ending}")),
        None => Some(format!("{stem}/index.{ending}")),
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
