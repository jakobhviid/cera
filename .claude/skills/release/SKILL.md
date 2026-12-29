---
name: release
description: Use to build or publish a release of Cera, or when the maintainer asks to "make a build", "make a beta", "make a stable release" or "build the tarball" - build once with ci/release.sh build (the gate and Linux's tarball in the toolbox, the Flatpak bundle in a container, one manifest), then publish the same files with ci/release.sh publish BUILD beta|stable (the signed tag, the GitHub release, the Homebrew casks in jakobhviid/homebrew-tap). The naming (a version and a build number, no channel), what each step checks, and the traps. AGENTS.md, "Versioning", has the rules; this is the procedure. Vox Nubis's release skill is the fuller original (the Mac, Sparkle), for when Cera gets those.
---

# Releasing Cera

AGENTS.md, "Versioning", has the rules; ROADMAP.md, "Releases", the approved pattern (Vox Nubis's). Run from the main
checkout on the workstation, with `gh` signed in and the SSH agent holding the signing key. Nothing on GitHub builds a
release.

| The maintainer asks | Command | What it does |
|---|---|---|
| "make a build", "try it in the VM" | `ci/release.sh build [REF] [--vm]` | A candidate in `target/builds/VERSION-BUILD/` |
| "make a beta" | `ci/release.sh publish BUILD beta` | That build's files as a pre-release, the `cera@beta` cask |
| "make a stable release" | `ci/release.sh publish BUILD stable` | The same files as the release (Latest), both casks, `main` |
| "what is the next version" | `ci/release.sh` | The version from the tags |
| "publish the page", a change to `site/` | `ci/release.sh page [--dry-run]` | The page from the releases, pushed to `gh-pages` |

`BUILD` is a build number, a build's folder name or `latest`; `ci/release.sh builds` lists them.

**`build [REF] [--version X.Y.Z] [--vm] [--no-gate]`** (default `develop`): a clean worktree of the commit
(`~/.cache/cera-release/cera`), the version from `ci/version.sh` there (or `--version`; the first release has no tag
to count from and needs it), the build number `date -u +%Y%m%d%H%M`, then, each step's log in `logs/`: the gate in
the toolbox `cera`; the AppStream `<releases>` written into the worktree; `linux/packaging/cera-tarball.sh`, which
holds `bin/cera --version` to "Cera VERSION (build BUILD)" and every library to the toolbox's; the Flatpak bundle
from the same worktree (`linux/flatpak/source-archive.sh` in the toolbox vendors the crates and writes the version
in, then `linux/flatpak/build.sh --from` runs `flatpak-builder` in the podman image `localhost/cera-flatpak-builder`,
the manifest holding `cera --version` to the same line; `logs/flatpak.log`); `SHA256SUMS` of both; `manifest.json`,
which `publish` uploads every file of. The Rust caches stay in `target/release-cache` (the first build takes long: the SDK twice, the gate's
debug build and the release build), the Flatpak's runtime, SDK and downloads in `~/.cache/cera-flatpak`
(`CERA_FLATPAK_HOME`; the first build fetches GNOME 51's SDK from Flathub). `--vm` unpacks it into tester's `~/.local/opt/cera` in the GNOME lab VM (also
`ci/release.sh vm [BUILD]`); run it there with `lab/gnome-vm/run-in-session.sh -d /home/tester/.local/opt/cera/bin/cera`.

**Before beta:** the build on the GNOME VM: it starts, About says its version, the icon shows, an account opens or
the sign-in page shows. The Flatpak too, when the package touched it: `flatpak install --user` the bundle as tester
(the `lab-desktop-vm` skill, "The Flatpak"), then uninstall it. The released app is `dev.hviid.Cera` with its own folder (`~/.local/share/cera`) and keyring
entries, apart from the debug build's (`dev.hviid.Cera.Dev`, `cera-dev-build`), so it starts with no account.

**`publish BUILD beta [--notes FILE] [--dry-run]`** holds each file to the manifest, checks the commit is on
`origin/develop`, tags it `vVERSION-build.BUILD` (signed) and pushes the tag, makes the release as a draft titled
"Cera VERSION (build BUILD)" with the files and the notes (`--notes FILE`, else the commit subjects since the last
tag), holds the uploaded files' digests to the build's, publishes it as a pre-release (never Latest), and writes
`Casks/cera@beta.rb` in a clone of the tap (`ci/cask.py`, the tap's README made again by its `scripts/gen-readme.py`),
committed to its `main` as "cera@beta VERSION (build BUILD)" and pushed over SSH.

**`publish BUILD stable`** does the same with the tag `vVERSION`, the title "Cera VERSION", Latest, the notes the
maintainer approved in `docs/releases/VERSION.md` (none, and it stops), both casks, and moves `main` forward to the
commit. Before stable: time on beta without a blocking report, notes the maintainer approved, `docs/parity.md` read.

**`page [--dry-run]`**, and the last step of every publish: `site/build.py` builds the page (`jakob.hviid.phd/cera`,
DESIGN.md, "The website") from the releases as GitHub has them, with this checkout's `site/`, and the result replaces
the `gh-pages` branch's files, committed and pushed (GitHub Pages serves the branch). A failed page does not undo a
publish: it says so, and `page` runs it again. `--dry-run` shows what would change on `gh-pages`. To look at it
first: `site/build-latest.sh [--placeholders] OUT` and open `OUT/index.html`.

## The names

| What | Beta | Stable |
|---|---|---|
| The app (About, `--version`) | 0.1.0 (build 202612261800) | the same |
| The files | `cera-0.1.0-202612261800-x86_64.tar.gz`, `cera-0.1.0-202612261800-x86_64.flatpak`, `SHA256SUMS` | the same files |
| The tag | `v0.1.0-build.202612261800` | `v0.1.0`, the same commit |
| The release | "Cera 0.1.0 (build 202612261800)", a pre-release | "Cera 0.1.0", Latest |
| The casks | `cera@beta`: `version "0.1.0,202612261800"` | both |

## The tap

`jakobhviid/homebrew-tap`, pushed from here with the maintainer's SSH key. Cera's own deploy key is on the tap
(`cera-release`, read-write), its private half the repository's `TAP_DEPLOY_KEY` secret, as each project of the
maintainer's has, for a workflow that might one day push the tap; nothing uses it yet. The tap's own checks (its
workflows: the README's list, `brew audit` and style on a changed cask) run on its push: look at them after a
publish (`gh run list -R jakobhviid/homebrew-tap --limit 3`).

## Traps

- **The signing key:** tags are signed with the SSH agent's key. An empty agent stops `publish`: ask the maintainer to
  load it (`just auth`), never tag unsigned.
- **The repository must be public** for Homebrew to fetch a release's files anonymously.
- **A version tagged on another commit** stops `build` (`--version` chooses another); a stable version already
  released stops `publish`.
- **OpenSSL is built in** on Linux (ARCHITECTURE.md, "Linux", "SQLCipher's OpenSSL"), so a fix to OpenSSL reaches
  Cera with a build, not from the distribution: before a build, `cargo update -p openssl-src --dry-run` shows whether
  a newer OpenSSL is out; take it on develop with its own commit (`fix(build): OpenSSL X.Y.Z`), and the gate, before
  building. The tarball's script stops a window that needs the system's `libssl` or `libcrypto`, or exports OpenSSL's
  symbols.
- **`/tmp` on the workstation is RAM:** `ci/release.sh` keeps its temporary files in `target/release-tmp`.
- **Desktop search from the cask:** GNOME Shell reads search providers only from `XDG_DATA_DIRS`. The cask puts the
  provider's `.ini` in `$(brew --prefix)/share/cera/gnome-shell/search-providers` and writes
  `~/.config/environment.d/60-cera.conf` adding that folder (a `write_file` step before install, an `artifact` into
  the home folder, so uninstalling removes it); it works from the next login, which the caveats say. Never Homebrew's
  whole `share`: every formula's desktop entries would join the app grid. Testing a cask from a file needs a tap
  (`brew tap-new --no-git`, `brew trust --tap`); run `brew uninstall` with `HOMEBREW_NO_AUTOREMOVE=1`, or it removes
  the workstation's orphaned formulae.
- **The Flatpak's download** of libspelling from download.gnome.org can time out; `flatpak-builder` keeps what it
  fetched in `~/.cache/cera-flatpak/state/downloads`, so a retry or a copy of Vox Nubis's
  (`~/.cache/vox-nubis-flatpak/state/downloads`) gets past it.
- **The icons** are drawn by `linux/packaging/icons/draw.py`; the tarball installs `dev.hviid.Cera.svg` and
  `dev.hviid.Cera-symbolic.svg` alone (the other looks are for the App Icon setting, not built). `picture/` (the icon cut to its bounds) is for pictures
  of it, the website's and the card's, never installed.
