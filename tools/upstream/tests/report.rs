//! A report from end to end, on a throwaway upstream with two tagged versions.

use std::path::Path;
use std::process::Command;

use cera_upstream::check::{check, check_clones};
use cera_upstream::manifest::Manifest;
use cera_upstream::report::{diff_for_use, report};

fn git(dir: &Path, args: &[&str]) -> String {
    // A throwaway repository of the test's own: no signing, a fixed author.
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn lock(version: &str) -> String {
    format!("version = 4\n\n[[package]]\nname = \"a\"\nversion = \"{version}\"\n")
}

const PATCH_ONE: &str = "--- a/src/a/one.rs\n+++ b/src/a/one.rs\n@@ -1 +1 @@\n-fn one() {}\n+fn one() { patched() }\n";
const PATCH_TWO: &str = "--- a/src/b/two.rs\n+++ b/src/b/two.rs\n@@ -1 +1 @@\n-fn two() {}\n+fn two() { patched() }\n";

#[test]
fn reports_what_changed_by_use_and_which_patches_break() {
    let folder = tempfile::tempdir().unwrap();
    let upstream = folder.path().join("upstream");
    let root = folder.path().join("cera");

    // Upstream, version 1 and version 2.
    write(&upstream.join("src/a/one.rs"), "fn one() {}\n");
    write(&upstream.join("src/b/two.rs"), "fn two() {}\n");
    write(&upstream.join("src/c/three.rs"), "fn three() {}\n");
    write(&upstream.join("Cargo.lock"), &lock("1.0.0"));
    git(&upstream, &["init", "--quiet"]);
    git(&upstream, &["add", "."]);
    git(&upstream, &["commit", "--quiet", "-m", "one"]);
    git(&upstream, &["tag", "v1"]);
    let first = git(&upstream, &["rev-parse", "HEAD"]);
    write(&upstream.join("src/a/one.rs"), "fn one() -> u8 { 1 }\n");
    write(&upstream.join("src/b/new.rs"), "fn new() {}\n");
    write(&upstream.join("src/c/three.rs"), "fn three() -> u8 { 3 }\n");
    write(&upstream.join("Cargo.lock"), &lock("1.0.1"));
    git(&upstream, &["add", "."]);
    git(&upstream, &["commit", "--quiet", "-m", "two"]);
    git(&upstream, &["tag", "v2"]);

    // Cera, with a copy of version 1, two patches and two uses.
    write(&root.join("third_party/up/src/a/one.rs"), "fn one() { patched() }\n");
    write(&root.join("third_party/up/src/b/two.rs"), "fn two() { patched() }\n");
    write(&root.join("third_party/up/Cargo.lock"), &lock("1.0.0"));
    write(&root.join("third_party/patches/0001-one.patch"), PATCH_ONE);
    write(&root.join("third_party/patches/0002-two.patch"), PATCH_TWO);
    write(&root.join("shared/a/lib.rs"), "");
    write(&root.join("shared/b.rs"), "");
    let text = format!(
        r#"
[sources.up]
name = "Upstream"
repository = "https://example.com/up"
clone = "{clone}"
revision = "{first}"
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
paths = ["src/b"]
"#,
        clone = upstream.display()
    );
    let manifest = Manifest::parse(&text).unwrap();
    assert_eq!(check(&root, &manifest), Vec::<String>::new());
    assert_eq!(check_clones(&root, &manifest), Vec::<String>::new());

    let found = report(&root, &manifest, "up", Some("v2")).unwrap();
    assert_eq!(found.from, first);
    assert_eq!(found.from_tags, ["v1"]);
    assert_eq!(found.to_tags, ["v2"]);
    assert!(found.patches[0].failure.is_some(), "{:?}", found.patches);
    assert_eq!(found.patches[1].failure, None);
    let paths = |index: usize| found.uses[index].changes.iter().map(|marked| marked.change.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(0), ["src/a/one.rs"]);
    assert_eq!(found.uses[0].changes[0].patched_by, ["0001-one.patch"]);
    assert_eq!(paths(1), ["src/b/new.rs"]);
    assert_eq!(found.elsewhere.iter().map(|change| change.path.as_str()).collect::<Vec<_>>(), ["Cargo.lock", "src/c/three.rs"]);
    let lock = found.lock.as_ref().unwrap();
    assert_eq!(lock.moved, [("a".to_owned(), "1.0.0".to_owned(), "1.0.1".to_owned())]);

    let markdown = found.to_markdown(false);
    assert!(markdown.contains("**does not apply**"), "{markdown}");
    assert!(markdown.contains("- M `src/a/one.rs` (patched by 0001-one.patch)"), "{markdown}");

    // The checklist names the broken patch, each changed use with its diff command, the lock, and the closing.
    let todo = found.to_todo(&["a".to_owned()]);
    assert!(todo.contains("Refresh `0001-one.patch`: it does not apply"), "{todo}");
    assert!(!todo.contains("`0002-two.patch`"), "{todo}");
    assert!(todo.contains("`shared/a` (built on): read `cargo run -p cera-upstream -- diff up shared/a --to"), "{todo}");
    assert!(todo.contains("Changed: `M src/a/one.rs`."), "{todo}");
    assert!(todo.contains("`shared/b.rs` (ported)"), "{todo}");
    assert!(todo.contains("Skim the 2 files changed where no use points"), "{todo}");
    assert!(todo.contains("`a` moved 1.0.0 → 1.0.1, and Cera's own `Cargo.toml` asks for it"), "{todo}");
    assert!(todo.contains("-- bump up "), "{todo}");
    assert!(todo.contains("Write into ROADMAP.md every item above not finished"), "{todo}");
    let numbers: Vec<usize> = todo
        .lines()
        .filter_map(|line| line.strip_prefix("- [ ] ")?.split('.').next()?.parse().ok())
        .collect();
    assert_eq!(numbers, (1..=numbers.len()).collect::<Vec<_>>(), "numbered in order");

    // The change under one use, to read before changing that part of Cera.
    let diff = diff_for_use(&root, &manifest, "up", "shared/a", Some("v2")).unwrap();
    assert!(diff.contains("+fn one() -> u8 { 1 }"), "{diff}");
    assert!(!diff.contains("three"), "{diff}");

    // The same revision on both sides is nothing to compare.
    let same = report(&root, &manifest, "up", Some("v1")).unwrap();
    assert!(same.uses.iter().all(|entry| entry.changes.is_empty()));
    assert!(same.to_markdown(false).contains("Nothing to compare"));
    assert!(same.to_todo(&[]).contains("Nothing to do"));
}

#[test]
fn the_check_finds_what_is_not_true() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    write(&root.join("third_party/up/src/a/one.rs"), "");
    std::fs::create_dir_all(root.join("third_party/patches")).unwrap();
    write(&root.join("shared/ported.rs"), "// Ported from WebClients, somewhere.\n");
    write(&root.join("shared/target/ignored.rs"), "// WebClients\n");
    let text = r#"
[sources.up]
name = "Upstream"
repository = "https://example.com/up"
clone = "../up"
revision = "aaa"
vendored = "third_party/up"
patches = "third_party/patches"
taken = ["src", "Cargo.lock"]

[sources.web]
name = "Web"
repository = "https://example.com/web"
clone = "../web"
revision = "bbb"
cited_as = "WebClients"

[[uses]]
cera = "shared/gone"
source = "up"
how = "built on"
paths = ["src/a", "src/missing", "elsewhere"]
"#;
    let problems = check(root, &Manifest::parse(text).unwrap());
    assert_eq!(
        problems,
        [
            "shared/gone (a use of up) is not in Cera",
            "up: Cargo.lock is taken but not in third_party/up",
            "shared/gone: src/missing is not in third_party/up",
            "shared/gone: elsewhere is not in third_party/up",
            "shared/gone: elsewhere is outside what up takes",
            "shared/ported.rs cites WebClients but is not recorded under a use of web",
        ]
    );
}
