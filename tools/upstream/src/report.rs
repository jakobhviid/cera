//! A report on one source: what changed from the revision Cera took to another, grouped by the part of Cera that
//! uses it, which changed files Cera's patches touch, whether the patches still apply, and which dependencies moved.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use crate::Error;
use crate::git::{Change, Git};
use crate::manifest::{Manifest, within};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub source: String,
    pub name: String,
    /// The source's clone, from Cera's root.
    pub clone: String,
    pub from: String,
    pub to: String,
    pub from_tags: Vec<String>,
    pub to_tags: Vec<String>,
    /// Commit dates, as `2026-06-24`, to see which way the comparison goes.
    pub from_date: String,
    pub to_date: String,
    pub uses: Vec<UseChanges>,
    /// Changes in a vendored copy that no use names: built as dependencies of what Cera uses.
    pub elsewhere: Vec<Change>,
    pub patches: Vec<PatchCheck>,
    pub lock: Option<LockChanges>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseChanges {
    pub cera: String,
    pub how: String,
    pub changes: Vec<Marked>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub change: Change,
    /// Cera's patches that touch this file.
    pub patched_by: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchCheck {
    pub name: String,
    pub touches: Vec<String>,
    /// Git's complaint if it does not apply on the new revision (after the patches before it).
    pub failure: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockChanges {
    pub moved: Vec<(String, String, String)>,
    pub added: Vec<(String, String)>,
    pub removed: Vec<(String, String)>,
}

impl LockChanges {
    pub fn is_empty(&self) -> bool {
        self.moved.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }
}

/// Builds the report on `source` from its recorded revision to `to` (the remote's newest when `None`).
pub fn report(root: &Path, manifest: &Manifest, source: &str, to: Option<&str>) -> Result<Report, Error> {
    let entry = manifest.source(source)?;
    let git = Git::new(root.join(&entry.clone));
    let from = git.resolve(&entry.revision)?;
    let to = match to {
        Some(revision) => git.resolve(revision)?,
        None => git.newest()?,
    };
    let paths: Vec<String> = match &entry.vendored {
        Some(vendored) => vendored.taken.clone(),
        None => {
            let set: BTreeSet<String> = manifest.uses_of(source).flat_map(|entry| entry.paths.clone()).collect();
            set.into_iter().collect()
        }
    };
    let changes = git.changes(&from, &to, &paths)?;

    let mut patches = Vec::new();
    let mut lock = None;
    if let Some(vendored) = &entry.vendored {
        let folder = root.join("target").join("upstream").join(source);
        git.export(&to, &vendored.taken, &folder)?;
        let applier = Git::new(&folder);
        for (name, path, text) in patch_files(&root.join(&vendored.patches))? {
            let failure = applier.apply(&path).err().map(|error| match error {
                Error::Git { message, .. } => message,
                other => other.to_string(),
            });
            patches.push(PatchCheck { name, touches: touched_by_patch(&text), failure });
        }
        if vendored.taken.iter().any(|taken| taken == "Cargo.lock") {
            let before = git.show(&from, "Cargo.lock").unwrap_or_default();
            let after = git.show(&to, "Cargo.lock").unwrap_or_default();
            lock = Some(compare_locks(&lock_versions(&before), &lock_versions(&after)));
        }
    }

    let (uses, elsewhere) = assign(manifest, source, &changes, &patches);
    Ok(Report {
        source: source.to_owned(),
        name: entry.name.clone(),
        clone: entry.clone.clone(),
        from_tags: git.tags_at(&from),
        to_tags: git.tags_at(&to),
        from_date: git.date(&from),
        to_date: git.date(&to),
        from,
        to,
        uses,
        elsewhere: if entry.vendored.is_some() { elsewhere } else { Vec::new() },
        patches,
        lock,
    })
}

/// The patches in a folder, in the order they apply: `(name, path, text)`.
fn patch_files(folder: &Path) -> Result<Vec<(String, std::path::PathBuf, String)>, Error> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "patch") {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let text = std::fs::read_to_string(&path)?;
            found.push((name, path, text));
        }
    }
    found.sort_by(|first, second| first.0.cmp(&second.0));
    Ok(found)
}

/// The files a patch changes, by their path in the source.
pub fn touched_by_patch(text: &str) -> Vec<String> {
    let mut touched = BTreeSet::new();
    let mut old: Option<String> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("--- ") {
            old = clean_patch_path(path, "a/");
        } else if let Some(path) = line.strip_prefix("+++ ")
            && let Some(path) = clean_patch_path(path, "b/").or_else(|| old.take())
        {
            touched.insert(path);
        }
    }
    touched.into_iter().collect()
}

fn clean_patch_path(path: &str, prefix: &str) -> Option<String> {
    // A path may be followed by a tab and a time stamp, as `diff -u` writes them.
    let path = path.split('\t').next().unwrap_or(path).trim();
    if path == "/dev/null" {
        return None;
    }
    Some(path.strip_prefix(prefix).unwrap_or(path).to_owned())
}

/// Puts each change under every use of the source that names it; what none names is returned apart.
pub fn assign(
    manifest: &Manifest,
    source: &str,
    changes: &[Change],
    patches: &[PatchCheck],
) -> (Vec<UseChanges>, Vec<Change>) {
    let mut uses: Vec<UseChanges> = manifest
        .uses_of(source)
        .map(|entry| UseChanges { cera: entry.cera.clone(), how: entry.how.clone(), changes: Vec::new() })
        .collect();
    let mut elsewhere = Vec::new();
    for change in changes {
        let patched_by: Vec<String> = patches
            .iter()
            .filter(|patch| patch.touches.iter().any(|touched| touched == &change.path))
            .map(|patch| patch.name.clone())
            .collect();
        let mut named = false;
        for (entry, changes) in manifest.uses_of(source).zip(uses.iter_mut()) {
            if entry.covers(&change.path) {
                changes.changes.push(Marked { change: change.clone(), patched_by: patched_by.clone() });
                named = true;
            }
        }
        if !named {
            elsewhere.push(change.clone());
        }
    }
    (uses, elsewhere)
}

/// The versions of each crate in a `Cargo.lock`.
pub fn lock_versions(text: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut versions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut name: Option<String> = None;
    for line in text.lines() {
        if line == "[[package]]" {
            name = None;
        } else if let Some(value) = quoted(line, "name = ") {
            name = Some(value);
        } else if let (Some(value), Some(crate_name)) = (quoted(line, "version = "), name.as_ref()) {
            versions.entry(crate_name.clone()).or_default().insert(value);
        }
    }
    versions
}

fn quoted(line: &str, prefix: &str) -> Option<String> {
    line.strip_prefix(prefix)?.strip_prefix('"')?.strip_suffix('"').map(str::to_owned)
}

/// Crates whose version changed, appeared or went. A crate kept at several versions counts as moved when the set
/// changes.
pub fn compare_locks(
    before: &BTreeMap<String, BTreeSet<String>>,
    after: &BTreeMap<String, BTreeSet<String>>,
) -> LockChanges {
    let mut changes = LockChanges::default();
    let join = |set: &BTreeSet<String>| set.iter().cloned().collect::<Vec<_>>().join(", ");
    for (name, old) in before {
        match after.get(name) {
            None => changes.removed.push((name.clone(), join(old))),
            Some(new) if new != old => changes.moved.push((name.clone(), join(old), join(new))),
            Some(_) => {}
        }
    }
    for (name, new) in after {
        if !before.contains_key(name) {
            changes.added.push((name.clone(), join(new)));
        }
    }
    changes
}

/// Whether a changed file only tests or shows the source (tests, benchmarks, snapshots, examples), listed apart.
pub fn is_test(path: &str) -> bool {
    path.split('/').any(|part| matches!(part, "tests" | "benches" | "snapshots" | "examples" | "fixtures" | "__fixtures__"))
        || path.ends_with(".snap")
        || path.ends_with(".spec.ts")
        || path.ends_with(".spec.js")
        || path.ends_with(".test.ts")
}

fn short(revision: &str) -> &str {
    revision.get(..12).unwrap_or(revision)
}

/// The folder a changed file is counted under in the summary of what no use names.
fn folder_of(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    let keep = parts.len().saturating_sub(1).clamp(1, 5);
    parts[..keep.min(parts.len())].join("/")
}

impl Report {
    /// The report as Markdown, to read or keep with the update's commit.
    pub fn to_markdown(&self, all: bool) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# {} (`{}`): {} → {}\n", self.name, self.source, short(&self.from), short(&self.to));
        if !self.from_date.is_empty() && !self.to_date.is_empty() {
            let _ = writeln!(out, "Dates: {} → {}\n", self.from_date, self.to_date);
            if self.to_date < self.from_date {
                out.push_str("**The new revision is older than Cera's:** this compares backwards.\n\n");
            }
        }
        if !self.from_tags.is_empty() || !self.to_tags.is_empty() {
            let tags = |tags: &[String]| if tags.is_empty() { "no tag".to_owned() } else { tags.join(", ") };
            let _ = writeln!(out, "Tags: {} → {}\n", tags(&self.from_tags), tags(&self.to_tags));
        }
        if self.from == self.to {
            out.push_str("Nothing to compare: the same revision.\n");
            return out;
        }
        if !self.patches.is_empty() {
            out.push_str("## Cera's patches on the new revision\n\n");
            for patch in &self.patches {
                match &patch.failure {
                    None => {
                        let _ = writeln!(out, "- `{}`: applies", patch.name);
                    }
                    Some(failure) => {
                        let first = failure.lines().next().unwrap_or("");
                        let _ = writeln!(out, "- `{}`: **does not apply**: {first}", patch.name);
                    }
                }
            }
            out.push('\n');
        }
        out.push_str("## What Cera uses that changed\n\n");
        for entry in &self.uses {
            if entry.changes.is_empty() {
                let _ = writeln!(out, "### `{}` ({}): unchanged\n", entry.cera, entry.how);
                continue;
            }
            let (tests, code): (Vec<&Marked>, Vec<&Marked>) =
                entry.changes.iter().partition(|marked| is_test(&marked.change.path));
            let _ = writeln!(
                out,
                "### `{}` ({}): {} files, {} of them tests or examples\n",
                entry.cera,
                entry.how,
                entry.changes.len(),
                tests.len()
            );
            let listed: Vec<&Marked> = if all { code.iter().chain(tests.iter()).copied().collect() } else { code };
            for marked in listed {
                let patched = if marked.patched_by.is_empty() {
                    String::new()
                } else {
                    format!(" (patched by {})", marked.patched_by.join(", "))
                };
                let _ = writeln!(out, "- {} `{}`{patched}", marked.change.status, marked.change.path);
            }
            if !all && !tests.is_empty() {
                let _ = writeln!(out, "- and {} tests or examples (`--all` lists them)", tests.len());
            }
            out.push('\n');
        }
        if !self.elsewhere.is_empty() {
            let _ = writeln!(out, "## Elsewhere in the copy: {} files\n", self.elsewhere.len());
            if all {
                for change in &self.elsewhere {
                    let _ = writeln!(out, "- {} `{}`", change.status, change.path);
                }
            } else {
                let mut folders: BTreeMap<String, usize> = BTreeMap::new();
                for change in &self.elsewhere {
                    *folders.entry(folder_of(&change.path)).or_default() += 1;
                }
                for (folder, count) in folders {
                    let _ = writeln!(out, "- `{folder}`: {count}");
                }
                out.push_str("\n(`--all` lists each file.)\n");
            }
            out.push('\n');
        }
        if let Some(lock) = &self.lock {
            if lock.is_empty() {
                out.push_str("## Dependencies (`Cargo.lock`): none moved\n\n");
            } else {
                let _ = writeln!(
                    out,
                    "## Dependencies (`Cargo.lock`): {} moved, {} added, {} removed\n",
                    lock.moved.len(),
                    lock.added.len(),
                    lock.removed.len()
                );
                for (name, old, new) in &lock.moved {
                    let _ = writeln!(out, "- {name} {old} → {new}");
                }
                for (name, version) in &lock.added {
                    let _ = writeln!(out, "- {name} {version} (added)");
                }
                for (name, version) in &lock.removed {
                    let _ = writeln!(out, "- {name} {version} (removed)");
                }
                out.push('\n');
            }
        }
        let _ = writeln!(
            out,
            "Next: `cera-upstream diff {} <use> --to {}` for each use that changed, then the procedure in \
             `third_party/README.md`.",
            self.source,
            short(&self.to)
        );
        out
    }
}

impl Report {
    /// The work an update takes, as a checklist an agent or a person goes through in order: every patch that broke
    /// or whose files changed, every part of Cera whose upstream changed, the dependencies that moved, and the steps
    /// that close an update. `direct` names the crates Cera's own manifest asks for, whose moves need a look.
    /// The `follow-proton` skill says how to work each item.
    pub fn to_todo(&self, direct: &[String]) -> String {
        let mut out = String::new();
        let to = short(&self.to);
        let source = &self.source;
        let _ = writeln!(out, "# Following {} (`{source}`): {} → {to}\n", self.name, short(&self.from));
        if !self.from_date.is_empty() {
            let _ = writeln!(out, "Dates: {} → {}", self.from_date, self.to_date);
        }
        if !self.to_tags.is_empty() {
            let _ = writeln!(out, "Tags of the new revision: {}", self.to_tags.join(", "));
        }
        out.push('\n');
        if self.from == self.to {
            out.push_str("Nothing to do: Cera follows this revision already.\n");
            return out;
        }
        let mut step = 0;
        let mut item = |out: &mut String, text: String| {
            step += 1;
            let _ = writeln!(out, "- [ ] {step}. {text}");
        };

        out.push_str("## Before\n\n");
        if self.to_date < self.from_date {
            item(&mut out, format!(
                "**Stop and ask the maintainer:** the new revision ({}) is older than Cera's ({}).",
                self.to_date, self.from_date
            ));
        }
        item(&mut out, format!(
            "Keep the report for the commit: `cargo run -p cera-upstream -- report {source} --to {to} > target/upstream/{source}-{to}.md`."
        ));
        if !self.patches.is_empty() {
            item(&mut out, format!(
                "Take the recorded paths at `{to}` into a clean copy (`third_party/README.md`, \"Updating the SDK\", step 2)."
            ));
        }
        out.push('\n');

        if !self.patches.is_empty() {
            let mut patch_items = Vec::new();
            for patch in &self.patches {
                let changed: Vec<&str> = self
                    .uses
                    .iter()
                    .flat_map(|entry| entry.changes.iter())
                    .map(|marked| marked.change.path.as_str())
                    .chain(self.elsewhere.iter().map(|change| change.path.as_str()))
                    .filter(|path| patch.touches.iter().any(|touched| touched == path))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                match &patch.failure {
                    Some(failure) => patch_items.push(format!(
                        "Refresh `{}`: it does not apply ({}). It touches {}. Read Proton's change to those files \
                         (`git -C {} diff {} {to} -- <file>`), redo the patch on the new code, and say in the \
                         commit why it is still needed or that it is not.",
                        patch.name,
                        failure.lines().next().unwrap_or(""),
                        code_list(&patch.touches),
                        self.clone,
                        short(&self.from),
                    )),
                    None if !changed.is_empty() => patch_items.push(format!(
                        "Check `{}`: it applies, but Proton changed {} under it. Confirm it still does what its \
                         `third_party/README.md` row says, or whether Proton now does it.",
                        patch.name,
                        code_list(&changed.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>()),
                    )),
                    None => {}
                }
            }
            if !patch_items.is_empty() {
                out.push_str("## Cera's patches\n\n");
                for text in patch_items {
                    item(&mut out, text);
                }
                out.push('\n');
            }
        }

        let changed_uses: Vec<&UseChanges> = self.uses.iter().filter(|entry| !entry.changes.is_empty()).collect();
        if !changed_uses.is_empty() {
            out.push_str("## What Cera uses\n\n");
            for entry in changed_uses {
                let (tests, code): (Vec<&Marked>, Vec<&Marked>) =
                    entry.changes.iter().partition(|marked| is_test(&marked.change.path));
                let mut text = format!(
                    "`{}` ({}): read `cargo run -p cera-upstream -- diff {source} {} --to {to}`.",
                    entry.cera, entry.how, entry.cera
                );
                if !code.is_empty() {
                    let paths: Vec<String> =
                        code.iter().map(|marked| format!("{} {}", marked.change.status, marked.change.path)).collect();
                    let _ = write!(text, " Changed: {}.", code_list(&paths));
                }
                if !tests.is_empty() {
                    let _ = write!(text, " And {} tests or examples.", tests.len());
                }
                let _ = write!(text, " {}", advice(&entry.how, !tests.is_empty()));
                item(&mut out, text);
            }
            out.push('\n');
        }

        if !self.elsewhere.is_empty() {
            out.push_str("## Elsewhere in the copy\n\n");
            item(&mut out, format!(
                "Skim the {} files changed where no use points (`report {source} --to {to} --all`): they are built as \
                 dependencies. Look for changes to what Cera's crates call (types, functions, settings) and new \
                 network calls; add a use to `third_party/upstream.toml` for any Cera turns out to rely on.",
                self.elsewhere.len()
            ));
            out.push('\n');
        }

        if let Some(lock) = self.lock.as_ref().filter(|lock| !lock.is_empty()) {
            out.push_str("## Dependencies\n\n");
            item(&mut out, format!(
                "Copy the new SDK `Cargo.lock` over Cera's root `Cargo.lock` and build ({} moved, {} added, {} removed).",
                lock.moved.len(),
                lock.added.len(),
                lock.removed.len()
            ));
            for (name, old, new) in &lock.moved {
                if direct.iter().any(|crate_name| crate_name == name) {
                    item(&mut out, format!(
                        "`{name}` moved {old} → {new}, and Cera's own `Cargo.toml` asks for it: update the requirement \
                         if pinned (`kuchikiki` and `html5ever` must match the SDK's HTML transformer) and run what uses it."
                    ));
                }
            }
            out.push('\n');
        }

        out.push_str("## Closing\n\n");
        item(&mut out, format!("`cargo run -p cera-upstream -- bump {source} {}`.", self.to));
        item(&mut out, "`cargo run -p cera-upstream -- check --clones`: the record is true at the new revision.".to_owned());
        item(&mut out, "The gate: `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.".to_owned());
        if !self.patches.is_empty() {
            item(&mut out, "Inside the copy, the tests of every crate a patch touches (`third_party/README.md`, step 4).".to_owned());
            item(&mut out, "Mark the update for a beta first: the SDK's database migrations cannot be undone.".to_owned());
        }
        item(&mut out, "Write into ROADMAP.md every item above not finished, and why.".to_owned());
        item(&mut out, format!(
            "Commit on a branch, the report's summary in the message (`chore(vendor): follow {source} to {to}`); \
             do not push unless the maintainer asks."
        ));
        out
    }
}

/// How many files an item names before it points to the full list.
const LISTED_AT_MOST: usize = 12;

fn code_list(paths: &[String]) -> String {
    let mut listed = paths.iter().take(LISTED_AT_MOST).map(|path| format!("`{path}`")).collect::<Vec<_>>().join(", ");
    if paths.len() > LISTED_AT_MOST {
        let _ = write!(listed, " and {} more (`report --all`)", paths.len() - LISTED_AT_MOST);
    }
    listed
}

/// What a kind of use asks of whoever goes through an update.
fn advice(how: &str, tests_changed: bool) -> &'static str {
    match (how, tests_changed) {
        ("ported", true) => {
            "Proton's tests changed: port their changes to Cera's tests first, see which fail, then bring the port \
             along until they pass. Keep where Cera differs on purpose (the file's module comment says where)."
        }
        ("ported", false) => {
            "Decide whether behaviour changed or only the code's shape; port a behaviour change with a test of it, \
             keeping where Cera differs on purpose (the file's module comment says where)."
        }
        ("built on", _) => {
            "Check every SDK call Cera makes into what changed (types, signatures, defaults); fix what no longer \
             builds or behaves as Cera assumes, with a test where the assumption was silent."
        }
        ("follows", _) => {
            "Cera matches something here (markup, a format, a constant): check it still does, and change Cera's \
             side with its test if not."
        }
        _ => "Check that what this part of Cera relies on still holds.",
    }
}

/// The upstream change under one use's paths: what to read before changing that part of Cera.
pub fn diff_for_use(
    root: &Path,
    manifest: &Manifest,
    source: &str,
    cera: &str,
    to: Option<&str>,
) -> Result<String, Error> {
    let entry = manifest.source(source)?;
    let paths: Vec<String> = manifest
        .uses_of(source)
        .filter(|entry| within(&entry.cera, cera) || entry.cera == cera)
        .flat_map(|entry| entry.paths.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if paths.is_empty() {
        return Err(Error::Manifest(format!("no use of {source} by {cera}")));
    }
    let git = Git::new(root.join(&entry.clone));
    let from = git.resolve(&entry.revision)?;
    let to = match to {
        Some(revision) => git.resolve(revision)?,
        None => git.newest()?,
    };
    git.diff(&from, &to, &paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        Manifest::parse(
            r#"
[sources.up]
name = "Upstream"
repository = "https://example.com/up"
clone = "../up"
revision = "aaa"
vendored = "third_party/up"
patches = "third_party/patches"
taken = ["src", "Cargo.lock"]

[[uses]]
cera = "shared/a"
source = "up"
how = "built on"
paths = ["src/a"]

[[uses]]
cera = "shared/b.rs"
source = "up"
how = "ported"
paths = ["src/a/one.rs", "src/b"]
"#,
        )
        .unwrap()
    }

    fn change(status: char, path: &str) -> Change {
        Change { status, path: path.into() }
    }

    #[test]
    fn reads_what_a_patch_touches() {
        let git_patch = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-x\n+y\n\
                         diff --git a/src/gone.rs b/src/gone.rs\n--- a/src/gone.rs\n+++ /dev/null\n\
                         diff --git a/src/new.rs b/src/new.rs\n--- /dev/null\n+++ b/src/new.rs\n";
        assert_eq!(touched_by_patch(git_patch), ["src/a.rs", "src/gone.rs", "src/new.rs"]);
        let diff_u = "--- a/src/c.rs\t2026-12-25 17:30:11.567 +0100\n+++ b/src/c.rs\t2026-12-25 17:30:11.568 +0100\n";
        assert_eq!(touched_by_patch(diff_u), ["src/c.rs"]);
    }

    #[test]
    fn puts_each_change_under_the_uses_that_name_it() {
        let changes = [change('M', "src/a/one.rs"), change('A', "src/a/two.rs"), change('D', "src/b/x.rs"), change('M', "src/c/y.rs")];
        let patches = [PatchCheck { name: "0001-x.patch".into(), touches: vec!["src/a/one.rs".into()], failure: None }];
        let (uses, elsewhere) = assign(&manifest(), "up", &changes, &patches);
        assert_eq!(uses[0].changes.iter().map(|marked| marked.change.path.as_str()).collect::<Vec<_>>(), ["src/a/one.rs", "src/a/two.rs"]);
        assert_eq!(uses[0].changes[0].patched_by, ["0001-x.patch"]);
        assert!(uses[0].changes[1].patched_by.is_empty());
        assert_eq!(uses[1].changes.iter().map(|marked| marked.change.path.as_str()).collect::<Vec<_>>(), ["src/a/one.rs", "src/b/x.rs"]);
        assert_eq!(elsewhere, [change('M', "src/c/y.rs")]);
    }

    #[test]
    fn tells_tests_from_code() {
        assert!(is_test("project/mail/rust/mail/mail-common/tests/acceptance/draft_send.rs"));
        assert!(is_test("src/snapshots/x.snap"));
        assert!(is_test("applications/calendar/src/app/components/calendar/layout.spec.ts"));
        assert!(!is_test("project/mail/rust/mail/mail-common/src/draft/compose.rs"));
        assert!(!is_test("packages/calendar/recurrence/recurring.ts"));
    }

    #[test]
    fn compares_locks() {
        let before = "[[package]]\nname = \"a\"\nversion = \"1.0.0\"\n\n[[package]]\nname = \"b\"\nversion = \"2.0.0\"\n\n\
                      [[package]]\nname = \"c\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"c\"\nversion = \"0.2.0\"\n";
        let after = "[[package]]\nname = \"a\"\nversion = \"1.0.1\"\n\n[[package]]\nname = \"c\"\nversion = \"0.1.0\"\n\n\
                     [[package]]\nname = \"c\"\nversion = \"0.2.0\"\n\n[[package]]\nname = \"d\"\nversion = \"4.0.0\"\n";
        let changes = compare_locks(&lock_versions(before), &lock_versions(after));
        assert_eq!(changes.moved, [("a".into(), "1.0.0".into(), "1.0.1".into())]);
        assert_eq!(changes.added, [("d".into(), "4.0.0".into())]);
        assert_eq!(changes.removed, [("b".into(), "2.0.0".into())]);
        assert!(compare_locks(&lock_versions(before), &lock_versions(before)).is_empty());
    }

    #[test]
    fn writes_markdown() {
        let changes = [change('M', "src/a/one.rs"), change('M', "src/deep/er/than/five/x.rs")];
        let patches = [
            PatchCheck { name: "0001-x.patch".into(), touches: vec!["src/a/one.rs".into()], failure: None },
            PatchCheck { name: "0002-y.patch".into(), touches: vec![], failure: Some("error: patch failed: src/q.rs:3\nmore".into()) },
        ];
        let (uses, elsewhere) = assign(&manifest(), "up", &changes, &patches);
        let report = Report {
            source: "up".into(),
            name: "Upstream".into(),
            clone: "../up".into(),
            from: "aaaaaaaaaaaaaaaa".into(),
            to: "bbbbbbbbbbbbbbbb".into(),
            from_tags: vec![],
            to_tags: vec!["v2".into()],
            from_date: "2026-06-24".into(),
            to_date: "2026-06-11".into(),
            uses,
            elsewhere,
            patches: patches.to_vec(),
            lock: Some(LockChanges { moved: vec![("a".into(), "1".into(), "2".into())], ..LockChanges::default() }),
        };
        let markdown = report.to_markdown(false);
        assert!(markdown.starts_with("# Upstream (`up`): aaaaaaaaaaaa → bbbbbbbbbbbb\n"), "{markdown}");
        assert!(markdown.contains("Tags: no tag → v2"));
        assert!(markdown.contains("- `0001-x.patch`: applies"));
        assert!(markdown.contains("- `0002-y.patch`: **does not apply**: error: patch failed: src/q.rs:3\n"));
        assert!(markdown.contains("Dates: 2026-06-24 → 2026-06-11\n\n**The new revision is older than Cera's:**"));
        assert!(markdown.contains("### `shared/a` (built on): 1 files, 0 of them tests or examples\n\n- M `src/a/one.rs` (patched by 0001-x.patch)"));
        assert!(markdown.contains("### `shared/b.rs` (ported): 1 files"));
        assert!(markdown.contains("## Elsewhere in the copy: 1 files\n\n- `src/deep/er/than/five`: 1"));
        assert!(markdown.contains("- a 1 → 2"));
        assert!(report.to_markdown(true).contains("- M `src/deep/er/than/five/x.rs`"));
    }
}
