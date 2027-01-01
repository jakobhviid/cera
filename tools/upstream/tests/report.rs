//! A report from end to end, on a throwaway upstream with two tagged versions.

use std::path::Path;
use std::process::Command;

use cera_upstream::check::{check, check_clones};
use cera_upstream::manifest::{Manifest, with_moves, with_revision};
use cera_upstream::report::{Part, diff_for_use, moves, report};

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
    let diff = diff_for_use(&root, &manifest, "up", "shared/a", Some("v2"), Part::Recorded).unwrap();
    assert!(diff.contains("+fn one() -> u8 { 1 }"), "{diff}");
    assert!(!diff.contains("three"), "{diff}");

    // The same revision on both sides is nothing to compare.
    let same = report(&root, &manifest, "up", Some("v1")).unwrap();
    assert!(same.uses.iter().all(|entry| entry.changes.is_empty()));
    assert!(same.to_markdown(false).contains("Nothing to compare"));
    assert!(same.to_todo(&[]).contains("Nothing to do"));
}

// A ported source recorded by file: Proton moves a recorded file (and one into `index.ts`'s place) and changes a
// helper it imports. The report follows the move, the diff shows only the move's change, the helper is named, and
// bump rewrites the record.
#[test]
fn follows_moves_and_what_ported_files_import() {
    let folder = tempfile::tempdir().unwrap();
    let web = folder.path().join("web");
    let root = folder.path().join("cera");
    let long = (0..40).map(|line| format!("export const line{line} = {line};\n")).collect::<String>();
    write(&web.join("packages/shared/lib/calendar/alarms.ts"), &format!("import {{ when }} from '../helpers/when';\n{long}"));
    write(&web.join("packages/shared/lib/helpers/when.ts"), "export const when = () => 1;\n");
    write(&web.join("packages/shared/lib/i18n/index.ts"), &long);
    write(&web.join("packages/shared/lib/types.ts"), "export type T = 1;\n");
    git(&web, &["init", "--quiet"]);
    git(&web, &["add", "."]);
    git(&web, &["commit", "--quiet", "-m", "one"]);
    let first = git(&web, &["rev-parse", "HEAD"]);
    std::fs::remove_file(web.join("packages/shared/lib/calendar/alarms.ts")).unwrap();
    write(
        &web.join("packages/calendar/alarms.ts"),
        &format!("import {{ when }} from '@proton/shared/lib/helpers/when';\nimport type {{ T }} from '@proton/shared/lib/types';\n{long}export const added = 1;\n"),
    );
    write(&web.join("packages/shared/lib/helpers/when.ts"), "export const when = () => 2;\n");
    std::fs::remove_file(web.join("packages/shared/lib/i18n/index.ts")).unwrap();
    write(&web.join("packages/shared/lib/i18n.ts"), &format!("{long}export const more = 1;\n"));
    write(&web.join("packages/shared/lib/types.ts"), "export type T = 2;\n");
    git(&web, &["add", "-A"]);
    git(&web, &["commit", "--quiet", "-m", "two"]);
    git(&web, &["tag", "v2"]);

    write(&root.join("shared/alarms.rs"), "// Ported from Web.\n");
    write(&root.join("shared/i18n.rs"), "");
    let text = format!(
        r#"
[sources.web]
name = "Web"
repository = "https://example.com/web"
clone = "{clone}"
revision = "{first}"

[[uses]]
cera = "shared/alarms.rs"
source = "web"
how = "ported"
paths = ["packages/shared/lib/calendar/alarms.ts"]

[[uses]]
cera = "shared/i18n.rs"
source = "web"
how = "follows"
paths = ["packages/shared/lib/i18n/index.ts"]
"#,
        clone = web.display()
    );
    let manifest = Manifest::parse(&text).unwrap();
    let found = report(&root, &manifest, "web", Some("v2")).unwrap();
    let alarms = &found.uses[0];
    assert_eq!(alarms.changes.len(), 1);
    let moved = &alarms.changes[0].change;
    assert_eq!((moved.status, moved.moved_to.as_deref()), ('R', Some("packages/calendar/alarms.ts")));
    // The helper, though no use records it; not the type it now imports, nor anything outside the source.
    let imported: Vec<String> = alarms.imported.iter().map(|change| change.label()).collect();
    assert_eq!(imported, ["M packages/shared/lib/helpers/when.ts"]);
    let index = &found.uses[1].changes[0].change;
    assert_eq!(index.moved_to.as_deref(), Some("packages/shared/lib/i18n.ts"));

    let markdown = found.to_markdown(false);
    assert!(markdown.contains("- R `packages/shared/lib/calendar/alarms.ts` → `packages/calendar/alarms.ts`"), "{markdown}");
    assert!(markdown.contains("- imported, not recorded: M `packages/shared/lib/helpers/when.ts`"), "{markdown}");
    let todo = found.to_todo(&[]);
    assert!(todo.contains("Proton moved files"), "{todo}");
    assert!(todo.contains("Helpers its files import changed"), "{todo}");
    assert!(todo.contains("--imports"), "{todo}");

    // The move's diff is its change, not the whole file twice; the helpers come with --imports.
    let diff = diff_for_use(&root, &manifest, "web", "shared/alarms.rs", Some("v2"), Part::Recorded).unwrap();
    assert!(diff.contains("+export const added = 1;"), "{diff}");
    assert!(!diff.contains("-export const line5 = 5;"), "{diff}");
    assert!(!diff.contains("when = () => 2"), "{diff}");
    let helpers = diff_for_use(&root, &manifest, "web", "shared/alarms.rs", Some("v2"), Part::Imports).unwrap();
    assert!(helpers.contains("+export const when = () => 2;"), "{helpers}");
    assert!(!helpers.contains("added"), "{helpers}");

    // Bump follows the moves in the record.
    let moves = moves(&root, &manifest, "web", "v2").unwrap();
    let bumped = with_moves(&with_revision(&text, "web", "v2").unwrap(), &moves);
    assert!(bumped.contains(r#"paths = ["packages/calendar/alarms.ts"]"#), "{bumped}");
    assert!(bumped.contains(r#"paths = ["packages/shared/lib/i18n.ts"]"#), "{bumped}");
    assert!(bumped.contains(r#"revision = "v2""#), "{bumped}");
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

/// Meet's two sources on throwaway repositories, as Cera records them: the core's dependency, whose newest is a
/// branch head Proton's apps do not run (the mobile app's lock pins an older commit), and the web client's Meet
/// application beside the parts of Cera that follow it. Never the network: each "remote" is a local repository.
#[test]
fn follows_meets_core_by_its_pin_and_its_web_client_by_use() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("cera");
    let remote = |name: &str| folder.path().join("remote").join(name);
    let clone = |name: &str| folder.path().join("clones").join(name);
    let lock = |pinned: &str| {
        format!("[[package]]\nname = \"dep\"\nsource = \"git+file://{}.git?branch=main#{pinned}\"\n", remote("dep").display())
    };

    // The dependency: three commits, the second pinned by the mobile app's lock, the third its branch head.
    let dep = remote("dep");
    write(&dep.join("src/lib.rs"), "fn one() {}\n");
    git(&dep, &["init", "--quiet"]);
    git(&dep, &["add", "."]);
    git(&dep, &["commit", "--quiet", "-m", "one"]);
    let dep_first = git(&dep, &["rev-parse", "HEAD"]);
    write(&dep.join("src/lib.rs"), "fn one() -> u8 { 1 }\n");
    git(&dep, &["commit", "--quiet", "-am", "two"]);
    let dep_pinned = git(&dep, &["rev-parse", "HEAD"]);
    write(&dep.join("src/lib.rs"), "fn one() -> u8 { 3 }\n");
    git(&dep, &["commit", "--quiet", "-am", "three"]);
    let dep_head = git(&dep, &["rev-parse", "HEAD"]);

    // The mobile app: its lock pinned the dependency at the first commit, then at the second.
    let app = remote("app");
    write(&app.join("rust/Cargo.lock"), &lock(&dep_first));
    write(&app.join("rust/crates/meet-core/src/lib.rs"), "fn core() {}\n");
    git(&app, &["init", "--quiet"]);
    git(&app, &["add", "."]);
    git(&app, &["commit", "--quiet", "-m", "app one"]);
    let app_first = git(&app, &["rev-parse", "HEAD"]);
    write(&app.join("rust/Cargo.lock"), &lock(&dep_pinned));
    git(&app, &["commit", "--quiet", "-am", "app two"]);

    // The web client: Meet's key provider changes, its waiting room does not.
    let web = remote("web");
    write(&web.join("applications/meet/src/app/utils/ProtonMeetKeyProvider.ts"), "export const salt = 'a';\n");
    write(&web.join("applications/meet/src/app/hooks/useWaitingRoom.ts"), "export const wait = 1;\n");
    git(&web, &["init", "--quiet"]);
    git(&web, &["add", "."]);
    git(&web, &["commit", "--quiet", "-m", "web one"]);
    let web_first = git(&web, &["rev-parse", "HEAD"]);
    write(&web.join("applications/meet/src/app/utils/ProtonMeetKeyProvider.ts"), "export const salt = 'b';\n");
    git(&web, &["commit", "--quiet", "-am", "web two"]);

    for name in ["dep", "app", "web"] {
        std::fs::create_dir_all(clone(name).parent().unwrap()).unwrap();
        let output = Command::new("git").args(["clone", "--quiet"]).arg(remote(name)).arg(clone(name)).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    write(&root.join("third_party/meet/rust/Cargo.lock"), &lock(&dep_first));
    write(&root.join("third_party/meet/rust/crates/meet-core/src/lib.rs"), "fn core() {}\n");
    write(&root.join("third_party/meet-patches/README.md"), "");
    write(&root.join("third_party/dep/src/lib.rs"), "fn one() {}\n");
    write(&root.join("third_party/dep-patches/README.md"), "");
    write(&root.join("shared/cera-meet/lib.rs"), "");
    write(&root.join("shared/cera-call/frames.rs"), "");
    write(&root.join("shared/cera-core/meeting.rs"), "");
    let text = format!(
        r#"
[sources.meet]
name = "Meet's mobile app"
repository = "file://{app}"
clone = "{app_clone}"
revision = "{app_first}"
vendored = "third_party/meet"
patches = "third_party/meet-patches"
taken = ["rust/Cargo.lock", "rust/crates/meet-core/src"]

[sources.dep]
name = "Meet's dependency"
repository = "file://{dep}"
clone = "{dep_clone}"
revision = "{dep_first}"
pinned_by = "meet:rust/Cargo.lock"
vendored = "third_party/dep"
patches = "third_party/dep-patches"
taken = ["src"]

[sources.webclients]
name = "Proton's web apps"
repository = "https://example.com/WebClients"
clone = "{web_clone}"
revision = "{web_first}"

[[uses]]
cera = "shared/cera-meet"
source = "meet"
how = "built on"
paths = ["rust/crates/meet-core/src"]

[[uses]]
cera = "shared/cera-call/frames.rs"
source = "webclients"
how = "follows"
paths = ["applications/meet/src/app/utils/ProtonMeetKeyProvider.ts"]

[[uses]]
cera = "shared/cera-core/meeting.rs"
source = "webclients"
how = "follows"
paths = ["applications/meet/src/app/hooks/useWaitingRoom.ts"]
"#,
        app = app.display(),
        dep = dep.display(),
        app_clone = clone("app").display(),
        dep_clone = clone("dep").display(),
        web_clone = clone("web").display(),
    );
    let manifest = Manifest::parse(&text).unwrap();
    assert_eq!(manifest.source("dep").unwrap().pinned_by.as_deref(), Some("meet:rust/Cargo.lock"));

    // The dependency goes to the commit the app's newest lock pins, not to its own newest.
    let found = report(&root, &manifest, "dep", None).unwrap();
    assert_eq!(found.to, dep_pinned);
    assert_ne!(found.to, dep_head);
    // A revision asked for is taken as asked.
    assert_eq!(report(&root, &manifest, "dep", Some(&dep_head)).unwrap().to, dep_head);
    // The mobile app itself, with no pin, goes to its newest (nothing of the core changed in its second commit).
    let core = report(&root, &manifest, "meet", None).unwrap();
    assert!(core.uses[0].changes.is_empty());

    // The web client: the use whose file changed lists it; the other is unchanged; the todo names the part of Cera.
    let web = report(&root, &manifest, "webclients", None).unwrap();
    let changed: Vec<(&str, usize)> = web.uses.iter().map(|used| (used.cera.as_str(), used.changes.len())).collect();
    assert_eq!(changed, [("shared/cera-call/frames.rs", 1), ("shared/cera-core/meeting.rs", 0)]);
    let todo = web.to_todo(&[]);
    assert!(todo.contains("shared/cera-call/frames.rs"), "{todo}");
    let diff = diff_for_use(&root, &manifest, "webclients", "shared/cera-call/frames.rs", None, Part::Recorded).unwrap();
    assert!(diff.contains("+export const salt = 'b';"), "{diff}");

    // The record is true to the tree (offline) and to the clones.
    assert!(check(&root, &manifest).is_empty(), "{:?}", check(&root, &manifest));
}
