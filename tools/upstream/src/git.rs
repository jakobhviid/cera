//! The few git operations a report needs, run with the `git` command on a clone. Clones may be shallow and partial
//! (`--filter=blob:none`): a revision missing from one is fetched alone, and file contents come as asked for.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;

pub struct Git {
    dir: PathBuf,
}

/// One file changed between two revisions.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Change {
    /// `A`dded, `M`odified, `D`eleted, or another of `git diff --name-status`'s letters.
    pub status: char,
    pub path: String,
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

    /// The files changed under `paths` from one revision to the other.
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
                Some(Change { status: status.chars().next()?, path: path.to_owned() })
            })
            .collect();
        changes.sort();
        Ok(changes)
    }

    /// The change itself under `paths`.
    pub fn diff(&self, from: &str, to: &str, paths: &[String]) -> Result<String, Error> {
        let mut args = vec!["diff", "--no-renames", from, to, "--"];
        args.extend(paths.iter().map(String::as_str));
        self.run(&args)
    }

    /// A file at a revision, if it is there.
    pub fn show(&self, revision: &str, path: &str) -> Option<String> {
        self.run(&["show", &format!("{revision}:{path}")]).ok()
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
